#include "looks.hpp"
#include "crash.hpp"

#include <algorithm>
#include <cctype>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <set>
#include <utility>

#include <swofty/json.hpp>

#include "status.hpp"

namespace f1m {

namespace {

std::string hex(uint64_t v)
{
    char b[24];
    std::snprintf(b, sizeof b, "%llx", static_cast<unsigned long long>(v));
    return b;
}

bool path_ok(const std::string &s, const char *root = looks::ASSET_ROOT)
{
    if (s.rfind(root, 0) != 0 || s.size() > 256 || s.find("..") != std::string::npos)
        return false;
    return std::all_of(s.begin(), s.end(), [](char c) {
        return std::isalnum(static_cast<unsigned char>(c)) || c == '_' || c == '/' || c == '.' || c == '-';
    });
}

bool split_path(const std::string &s, std::string *package, std::string *asset)
{
    auto dot = s.find('.');
    if (dot == std::string::npos || dot == 0 || dot + 1 >= s.size() || s.find('.', dot + 1) != std::string::npos)
        return false;
    *package = s.substr(0, dot);
    *asset = s.substr(dot + 1);
    return true;
}

bool name_ok(const std::string &s)
{
    return !s.empty() && s.size() <= 128 &&
           std::all_of(s.begin(), s.end(), [](char c) { return std::isalnum(static_cast<unsigned char>(c)) || c == '_'; });
}

} // namespace

bool Looks::call(uintptr_t object, uintptr_t function, std::vector<uint8_t> &params)
{
    uintptr_t ret = 0;
    return p_.call(process_event_, object, function, reinterpret_cast<uintptr_t>(params.data()), &ret);
}

bool Looks::fname(const std::string &text, uint64_t *out)
{
    auto in = r_.find_property(conv_, "InString");
    auto rv = r_.find_property(conv_, "ReturnValue");
    uint32_t total = 0;
    if (!in || !rv || in->size != 16 || rv->size != 8 || !p_.get(conv_ + ue::STRUCT_PROPS_SIZE, &total) || total < 24 ||
        total > 256)
        return false;
    std::u16string wide(text.begin(), text.end());
    wide.push_back(u'\0');
    std::vector<uint8_t> params(total, 0);
    uint64_t data = reinterpret_cast<uintptr_t>(wide.data());
    int32_t num = static_cast<int32_t>(wide.size());
    std::memcpy(params.data() + in->offset, &data, 8);
    std::memcpy(params.data() + in->offset + 8, &num, 4);
    std::memcpy(params.data() + in->offset + 12, &num, 4);
    if (!call(conv_cdo_, conv_, params))
        return false;
    std::memcpy(out, params.data() + rv->offset, 8);
    return *out != 0;
}

uintptr_t Looks::load(const std::string &path, std::string *why, bool ours)
{
    std::string package, asset;
    if (!path_ok(path, ours ? looks::ASSET_ROOT : "/Game/") || !split_path(path, &package, &asset) || !name_ok(asset)) {
        *why = "the asset path " + path + " is not a path under " + looks::ASSET_ROOT;
        return 0;
    }
    auto arg = r_.find_property(load_, "Asset");
    auto rv = r_.find_property(load_, "ReturnValue");
    uint32_t total = 0;
    if (!arg || !rv || arg->size != looks::SOFT_PTR_SIZE || rv->size != 8 || !p_.get(load_ + ue::STRUCT_PROPS_SIZE, &total) ||
        total < 48 || total > 256) {
        *why = "LoadAsset_Blocking does not have the layout the core knows";
        return 0;
    }
    uint64_t pkg = 0, name = 0;
    if (!fname(package, &pkg) || !fname(asset, &name)) {
        *why = "Conv_StringToName did not answer for " + path;
        return 0;
    }
    std::vector<uint8_t> params(total, 0);
    std::memcpy(params.data() + arg->offset + looks::SOFT_PTR_PATH, &pkg, 8);
    std::memcpy(params.data() + arg->offset + looks::SOFT_PTR_PATH + 8, &name, 8);
    trace_load("asset load of " + path + " begins");
    bool called = false;
    {
        crash::Step step("asset load");
        called = call(load_cdo_, load_, params);
    }
    trace_load("asset load of " + path + (called ? " returned" : " faulted"));
    if (!called) {
        *why = "LoadAsset_Blocking faulted for " + path;
        return 0;
    }
    uintptr_t obj = 0;
    std::memcpy(&obj, params.data() + rv->offset, 8);
    if (!obj || r_.object_name(obj) != asset) {
        *why = "the game did not load " + path;
        return 0;
    }
    return obj;
}

bool Looks::alive(uintptr_t object, int32_t index, int32_t serial, const std::string &name, const std::string &cls) const
{
    return object && index >= 0 && r_.object(index) == object && r_.item_serial(index) == serial &&
           r_.object_name(object) == name && r_.class_name(object) == cls;
}

namespace {

std::string path_name(const Reflection &r, uintptr_t obj)
{
    uintptr_t outer = r.outer_of(obj);
    if (obj && r.class_name(obj) != "Package" && outer && r.class_name(outer) == "Package")
        return r.object_name(outer) + "." + r.object_name(obj);
    return {};
}

std::string soft_text(const Reflection &r, const uint8_t *names)
{
    uint32_t n[4];
    std::memcpy(n, names, sizeof n);
    return r.name(n[0], n[1]) + "." + r.name(n[2], n[3]);
}

} // namespace

Status Looks::parse(const swofty::json::Value &in, std::vector<Write> *out, bool *gate_cars)
{
    const auto *list = in["writes"].if_array();
    if (!in.is_object() || !list || list->empty() || list->size() > looks::MAX_WRITES || !in["set"].is_string())
        return Status::refused(
            "a look set is {\"set\": \"<id>\", \"writes\": [{\"class\", \"property\", \"asset\"}, ...]} with 1 to " +
            std::to_string(looks::MAX_WRITES) + " writes");
    *gate_cars = false;
    if (!in["gate"].is_null()) {
        if (!in["gate"].is_string() || in["gate"].as_string() != looks::GATE_CARS)
            return Status::refused(std::string("a set's gate is \"") + looks::GATE_CARS + "\" or absent");
        *gate_cars = true;
    }
    for (const auto &w : *list) {
        if (!w["object"].is_null()) {
            Write x;
            x.object = std::string(w["object"].as_string());
            const auto *pairs = w["soft_paths"].if_object();
            std::string package, asset;
            bool ok = w["object"].is_string() && path_ok(x.object, "/Game/") && split_path(x.object, &package, &asset) &&
                      name_ok(asset) && pairs && !pairs->empty() && pairs->size() <= looks::MAX_SOFT_PATHS &&
                      w["class"].is_null() && w["property"].is_null() && w["asset"].is_null() && w["class_asset"].is_null();
            if (ok)
                for (const auto &[from, to] : *pairs) {
                    std::string to_path(to.as_string());
                    ok = ok && path_ok(from, "/Game/") && split_path(from, &package, &asset) && name_ok(asset) &&
                         to.is_string() && path_ok(to_path) && split_path(to_path, &package, &asset) && name_ok(asset);
                    x.soft_paths[from] = to_path;
                }
            if (!ok)
                return Status::refused("a soft paths write is {\"object\": \"/Game/<path>.<name>\", \"soft_paths\": "
                                       "{\"/Game/<stock path>.<name>\": \"" +
                                       std::string(looks::ASSET_ROOT) + "<year>/<path>.<name>\"}} with 1 to " +
                                       std::to_string(looks::MAX_SOFT_PATHS) + " paths and no class: " + x.object);
            out->push_back(std::move(x));
            continue;
        }
        Write x{std::string(w["class"].as_string()),
                std::string(w["property"].as_string()),
                std::string(w["asset"].as_string()),
                std::string(w["class_asset"].as_string()),
                w["exact"].as_bool(),
                {},
                {}};
        std::string package, asset;
        if (!name_ok(x.cls) || !name_ok(x.property) || !path_ok(x.asset) || !split_path(x.asset, &package, &asset) ||
            (!x.class_asset.empty() && !path_ok(x.class_asset, "/Game/")))
            return Status::refused("a write is {\"class\": \"<name>\", \"property\": \"<name>\", \"asset\": \"" +
                                   std::string(looks::ASSET_ROOT) + "<year>/...\"}: " + x.cls + "." + x.property);
        out->push_back(std::move(x));
    }
    return select_targets(in, out);
}

Status Looks::select_targets(const swofty::json::Value &in, std::vector<Write> *writes)
{
    const auto *list = in["targets"].if_array();
    if (!in["targets"].is_null() && (!list || list->empty()))
        return Status::refused("a set's targets is a non-empty list of \"Class.Property\"");
    if (!list)
        return Status::good();
    std::set<std::string> wanted;
    for (const auto &t : *list) {
        if (!t.is_string())
            return Status::refused("a set's targets is a non-empty list of \"Class.Property\"");
        wanted.insert(std::string(t.as_string()));
    }
    std::vector<Write> kept;
    std::set<std::string> found;
    for (auto &w : *writes) {
        std::string key = w.object.empty() ? w.cls + "." + w.property : w.object;
        if (wanted.count(key)) {
            found.insert(key);
            kept.push_back(std::move(w));
        }
    }
    for (const auto &key : wanted)
        if (!found.count(key))
            return Status::refused("targets names " + key + ", which no write of the set has");
    *writes = std::move(kept);
    return Status::good();
}

bool Looks::dying(uintptr_t obj, int32_t index) const
{
    return (r_.object_flags(obj) & (ue::RF_BEGIN_DESTROYED | ue::RF_FINISH_DESTROYED)) ||
           (r_.item_flags(index) & (ue::ITEM_GARBAGE | ue::ITEM_UNREACHABLE | ue::ITEM_PENDING_KILL));
}

bool Looks::unfinished(uintptr_t obj) const
{
    uint32_t f = r_.object_flags(obj);
    return (f & (ue::RF_NEED_INITIALIZATION | ue::RF_NEED_LOAD | ue::RF_NEED_POST_LOAD | ue::RF_NEED_POST_LOAD_SUBOBJECTS |
                 ue::RF_WILL_BE_LOADED)) ||
           ((f & ue::RF_WAS_LOADED) && !(f & ue::RF_LOAD_COMPLETED));
}

Looks::~Looks()
{
    if (!applied_)
        return;
    std::string result;
    restore(&result);
}

void Looks::career_gone()
{
    std::string result;
    follow_ = false;
    Status st = restore(&result);
    note("follow: the career is unloaded: " + (st.ok() ? std::string("stock put back ") : text(st) + " ") + result);
}

Looks::Census Looks::census(const std::vector<Write> &writes, bool gate_cars) const
{
    Census out;
    struct Kind {
        bool match = false, car = false, exempt = false;
        std::string name;
    };
    std::map<uintptr_t, Kind> kinds;
    int32_t n = r_.count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = r_.object(i);
        uintptr_t cls = r_.class_of(obj);
        if (!obj || !cls || (r_.object_flags(obj) & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE)) || dying(obj, i))
            continue;
        auto it = kinds.find(cls);
        if (it == kinds.end()) {
            Kind k;
            k.name = r_.object_name(cls);
            for (const auto &w : writes)
                k.match = k.match || (w.object.empty() && (w.exact ? k.name == w.cls : r_.derives_from(cls, w.cls)));
            k.car = r_.derives_from(cls, looks::CAR_BASE);
            k.exempt = k.name == looks::CAR_EXEMPT;
            it = kinds.emplace(cls, k).first;
        }
        const Kind &k = it->second;
        if (!k.match && !(gate_cars && k.car))
            continue;
        out.live++;
        out.tally[k.name]++;
        bool blocks = gate_cars ? (k.car && !k.exempt) : true;
        if (gate_cars && k.exempt) {
            out.exempt++;
            out.exempt_objects.emplace_back(obj, i);
        }
        if (blocks) {
            out.blocking++;
            if (out.blockers.size() < 8)
                out.blockers.push_back(r_.object_name(obj) + " (" + k.name + ")");
        }
    }
    if (gate_cars)
        for (const char *name : {"BP_BaseCar2022_Actor_C", "UICar_C"})
            out.tally.emplace(name, 0);
    return out;
}

std::string Looks::census_text(const Census &c) const
{
    std::string classes;
    for (const auto &[name, count] : c.tally)
        classes += (classes.empty() ? "" : " ") + name + "=" + std::to_string(count);
    std::string blockers;
    for (const auto &b : c.blockers)
        blockers += (blockers.empty() ? "" : ", ") + b;
    return "blocking " + std::to_string(c.blocking) + ", exempt " + std::to_string(c.exempt) + ", classes {" + classes + "}" +
           (blockers.empty() ? "" : ": " + blockers);
}

std::string Looks::cutscene_readback(const Census &c, const std::vector<Write> &writes) const
{
    std::string out;
    for (const auto &[obj, index] : c.exempt_objects) {
        uintptr_t cls = r_.class_of(obj);
        for (const auto &w : writes) {
            if (!w.object.empty() || !(w.exact ? r_.object_name(cls) == w.cls : r_.derives_from(cls, w.cls)))
                continue;
            auto prop = r_.find_property(cls, w.property);
            if (!prop || prop->size > looks::TARGET_MAX + 16)
                continue;
            uint8_t buf[looks::SOFT_PTR_SIZE] = {};
            if (!p_.read(obj + prop->offset, buf, prop->size))
                continue;
            std::string value;
            if (prop->type == "ObjectProperty" && prop->size == 8) {
                uintptr_t ptr = 0;
                std::memcpy(&ptr, buf, 8);
                value = ptr ? path_name(r_, ptr) : "(empty)";
            } else {
                value = soft_text(r_, buf + (prop->type == "SoftObjectProperty" ? looks::SOFT_PTR_PATH : 0));
            }
            out += (out.empty() ? "" : "; ") + r_.object_name(obj) + "." + w.property + "=" + value;
        }
    }
    return out;
}

bool Looks::pointer_problem(uintptr_t holder, int32_t holder_index, uintptr_t value, std::string *why) const
{
    int32_t vi = r_.index_of(value);
    if (!value || vi < 0 || r_.object(vi) != value) {
        *why = "the pointer's value has no valid InternalIndex slot";
        return true;
    }
    if (!r_.class_of(value)) {
        *why = "the pointer's value has no class";
        return true;
    }
    if (dying(value, vi)) {
        *why = "the pointer's value is garbage, unreachable or pending kill";
        return true;
    }
    if (r_.item_cluster(vi) != 0) {
        *why = "the pointer's value sits in a garbage collection cluster";
        return true;
    }
    if (r_.item_cluster(holder_index) != 0) {
        *why = "the holder of the pointer (" + r_.object_name(holder) + ") sits in a garbage collection cluster";
        return true;
    }
    if (std::string blind; gc_blind(holder_index, &blind)) {
        *why = "the holder of the pointer (" + r_.object_name(holder) + ") " + blind;
        return true;
    }
    return false;
}

bool Looks::gc_blind(int32_t holder_index, std::string *why) const
{
    if (unscanned_hard_)
        return false;
    auto first = r_.first_gc_index();
    if (first && holder_index >= *first)
        return false;
    if (why)
        *why = first ? "is in the disregard-for-GC pool (index " + std::to_string(holder_index) + ", the collector traces from " +
                           std::to_string(*first) + "): it would keep nothing alive and the pointer would dangle"
                     : "is in an object array whose first garbage-collected index does not read";
    return true;
}

bool Looks::dangling(const Shape &s, uintptr_t value) const
{
    if (!value || value == s.loaded)
        return false;
    int32_t i = r_.index_of(value);
    if (i < 0 || r_.object(i) != value || !r_.class_of(value))
        return true;
    return s.want_class && !r_.is_subclass(r_.class_of(value), s.want_class);
}

uint64_t Looks::fingerprint(uintptr_t obj, int32_t index) const
{
    uint64_t name = 0;
    p_.read(obj + ue::OBJ_NAME, &name, sizeof name);
    uint64_t h = 0xcbf29ce484222325ull ^ static_cast<uint32_t>(r_.item_serial(index));
    for (uint64_t part : {static_cast<uint64_t>(r_.class_of(obj)), name, static_cast<uint64_t>(r_.outer_of(obj))})
        h = (h ^ part) * 0x100000001b3ull;
    return h;
}

std::string Looks::pointer_check() const
{
    auto first = r_.first_gc_index();
    std::string out = "ObjFirstGCIndex " + (first ? std::to_string(*first) : std::string("unread"));
    size_t null_n = 0, look_n = 0, other_n = 0, dangling_n = 0, blind_n = 0;
    std::string named;
    std::map<uintptr_t, std::vector<size_t>> classes;
    int32_t n = r_.count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = r_.object(i);
        uintptr_t cls = r_.class_of(obj);
        if (!obj || !cls)
            continue;
        auto it = classes.find(cls);
        if (it == classes.end()) {
            std::vector<size_t> ws;
            std::string name = r_.object_name(cls);
            for (size_t w = 0; w < writes_.size() && w < shapes_.size(); w++) {
                if (!shapes_[w].hard || shapes_[w].redirect)
                    continue;
                if (!(writes_[w].exact ? name == writes_[w].cls : r_.derives_from(cls, writes_[w].cls)))
                    continue;
                auto prop = r_.find_property(cls, writes_[w].property);
                if (prop && prop->offset == shapes_[w].offset && prop->size == 8)
                    ws.push_back(w);
            }
            it = classes.emplace(cls, std::move(ws)).first;
        }
        for (size_t w : it->second) {
            uintptr_t value = 0;
            if (!p_.get(obj + shapes_[w].offset, &value))
                continue;
            if (!value) {
                null_n++;
                continue;
            }
            int32_t vi = r_.index_of(value);
            bool live = vi >= 0 && r_.object(vi) == value && r_.class_of(value);
            bool blind = gc_blind(i);
            if (!live) {
                dangling_n++;
                if (dangling_n <= 6)
                    named += (named.empty() ? "" : ", ") + r_.object_name(obj) + "." + writes_[w].property + " (index " +
                             std::to_string(i) + ") = 0x" + hex(value);
            } else if (value == shapes_[w].loaded) {
                look_n++;
                blind_n += blind;
            } else {
                other_n++;
            }
        }
    }
    out += "; object pointers of written properties: " + std::to_string(null_n) + " empty, " + std::to_string(look_n) +
           " the look (" + std::to_string(blind_n) + " in holders the collector skips), " + std::to_string(other_n) +
           " another live object, " + std::to_string(dangling_n) + " dangling" + (named.empty() ? "" : ": " + named);
    for (size_t w = 0; w < writes_.size() && w < shapes_.size(); w++) {
        const Shape &s = shapes_[w];
        if (!s.hard || s.redirect)
            continue;
        out += "; " + writes_[w].property + " look " + s.loaded_name + " " +
               (alive(s.loaded, s.loaded_index, s.loaded_serial, s.loaded_name, s.loaded_class) ? "alive" : "gone");
    }
    size_t stale = 0, entries = 0, entries_look = 0, nested = 0, nested_look = 0;
    std::string stale_named;
    for (const auto &t : targets_) {
        bool here = r_.object(t.index) == t.object && r_.item_serial(t.index) == t.serial && r_.class_name(t.object) == t.cls;
        if (!here) {
            if (stale++ < 6)
                stale_named += (stale_named.empty() ? "" : ", ") + t.cls + " (index " + std::to_string(t.index) + ")";
            continue;
        }
        if (t.entry) {
            entries++;
            uint8_t now[looks::TARGET_MAX] = {};
            entries_look += p_.read(t.address, now, t.size) &&
                            std::memcmp(now + looks::SOFT_PTR_PATH, t.look + looks::SOFT_PTR_PATH, looks::NAMES_SIZE) == 0;
        }
        if (t.nested) {
            nested++;
            uint8_t now[looks::TARGET_MAX] = {};
            nested_look += p_.read(t.address, now, t.size) && same(t, now, t.look);
        }
    }
    out += "; targets " + std::to_string(targets_.size()) + ", " + std::to_string(stale) + " not in their slot any more" +
           (stale_named.empty() ? "" : " (" + stale_named + ")") + "; redirected map values " + std::to_string(entries_look) +
           " of " + std::to_string(entries) + " hold the season path" +
           (nested ? "; soft paths " + std::to_string(nested_look) + " of " + std::to_string(nested) + " hold the season path"
                   : std::string());
    return out;
}

bool Looks::redirect(const Write &w, size_t index, uintptr_t loaded, uintptr_t inner, const std::vector<Target> &holders,
                     Shape *shape, std::vector<Target> *out, std::string *why)
{
    auto m = r_.find_soft_map(inner);
    if (!m) {
        *why = r_.object_name(inner) + " has no map of soft pointers";
        return false;
    }
    if (!r_.is_subclass(r_.class_of(loaded), inner)) {
        *why = w.asset + " is not a " + r_.object_name(inner);
        return false;
    }
    auto season = r_.map_entries(loaded + m->offset, *m);
    if (!season || season->empty()) {
        *why = w.asset + "'s " + m->name + " does not read or is empty";
        return false;
    }
    std::map<uint8_t, std::array<uint8_t, looks::NAMES_SIZE>> look;
    for (const auto &e : *season) {
        int32_t sub = -1;
        std::array<uint8_t, looks::NAMES_SIZE> names{};
        if (!p_.get(e.value + ue::SOFT_PTR_SUBPATH_NUM, &sub) || sub != 0 ||
            !p_.read(e.value + ue::SOFT_PTR_NAMES, names.data(), names.size())) {
            *why = w.asset + "'s " + m->name + " has a value that does not read or has a sub path";
            return false;
        }
        look[e.key] = names;
    }
    std::set<uintptr_t> assets;
    for (const auto &t : holders) {
        uintptr_t stock = 0;
        if (!p_.get(t.address, &stock) || !stock) {
            *why = r_.object_name(t.object) + " holds no stock " + r_.object_name(inner);
            return false;
        }
        int32_t si = r_.index_of(stock);
        std::string path = path_name(r_, stock);
        if (si < 0 || r_.object(si) != stock || dying(stock, si) || !r_.is_subclass(r_.class_of(stock), inner) || path.empty() ||
            path.rfind(looks::ASSET_ROOT, 0) == 0) {
            *why = r_.object_name(t.object) + " does not hold a live stock " + r_.object_name(inner) + " with a path";
            return false;
        }
        assets.insert(stock);
    }
    if (assets.empty()) {
        *why = "no class default object or archetype holds a stock " + r_.object_name(inner);
        return false;
    }
    std::vector<Target> entries;
    for (uintptr_t a : assets) {
        auto values = r_.map_entries(a + m->offset, *m);
        std::string path = path_name(r_, a);
        if (!values) {
            *why = path + "'s " + m->name + " does not read";
            return false;
        }
        size_t matched = 0;
        int32_t ai = r_.index_of(a);
        for (const auto &e : *values) {
            auto it = look.find(e.key);
            if (it == look.end())
                continue;
            Target t;
            t.entry = true;
            t.key = e.key;
            t.object = a;
            t.index = ai;
            t.serial = r_.item_serial(ai);
            t.cls = r_.class_name(a);
            t.write = index;
            t.size = looks::SOFT_PTR_PATH + looks::NAMES_SIZE;
            t.address = e.value;
            int32_t sub = -1;
            if (!p_.read(t.address, t.stock, t.size) || !p_.get(t.address + ue::SOFT_PTR_SUBPATH_NUM, &sub) || sub != 0) {
                *why = path + "'s " + m->name + " has a value that does not read or has a sub path";
                return false;
            }
            std::memcpy(t.look + looks::SOFT_PTR_PATH, it->second.data(), looks::NAMES_SIZE);
            entries.push_back(t);
            matched++;
        }
        if (!matched) {
            *why = path + " has none of the keys of " + w.asset;
            return false;
        }
        shape->stock_paths.insert(path);
    }
    shape->redirect = true;
    shape->map = *m;
    shape->map_class = r_.object_name(inner);
    shape->entries = std::move(look);
    out->insert(out->end(), entries.begin(), entries.end());
    return true;
}

size_t Looks::follow_redirect(size_t w, uintptr_t obj, int32_t index, std::map<uintptr_t, size_t> &known,
                              std::vector<Target> *added, size_t *rewrote)
{
    crash::Writing writing("car looks");
    const Shape &s = shapes_[w];
    if (!s.stock_paths.count(path_name(r_, obj)))
        return 0;
    cyc_.assets.insert(obj);
    auto values = r_.map_entries(obj + s.map.offset, s.map);
    if (!values)
        return 0;
    constexpr uint32_t size = looks::SOFT_PTR_PATH + looks::NAMES_SIZE;
    size_t n = 0;
    std::vector<uintptr_t> at;
    for (const auto &e : *values) {
        auto it = s.entries.find(e.key);
        if (it == s.entries.end())
            continue;
        uint8_t look[looks::TARGET_MAX] = {}, now[looks::TARGET_MAX] = {};
        std::memcpy(look + looks::SOFT_PTR_PATH, it->second.data(), looks::NAMES_SIZE);
        int32_t sub = -1;
        if (!p_.read(e.value, now, size) || !p_.get(e.value + ue::SOFT_PTR_SUBPATH_NUM, &sub) || sub != 0)
            continue;
        bool have = std::memcmp(now + looks::SOFT_PTR_PATH, look + looks::SOFT_PTR_PATH, looks::NAMES_SIZE) == 0;
        auto k = known.find(e.value);
        if (k != known.end()) {
            Target &t = targets_[k->second];
            if (t.object == obj && t.serial == r_.item_serial(index)) {
                if (!have && p_.write(e.value, look, size)) {
                    (*rewrote)++;
                    at.push_back(e.value);
                }
                continue;
            }
            t.address = 0;
        }
        if (have)
            continue;
        Target t;
        t.entry = true;
        t.key = e.key;
        t.object = obj;
        t.index = index;
        t.serial = r_.item_serial(index);
        t.cls = r_.class_name(obj);
        t.write = w;
        t.size = size;
        t.address = e.value;
        std::memcpy(t.stock, now, size);
        std::memcpy(t.look, look, size);
        uint8_t back[looks::TARGET_MAX] = {};
        if (!p_.write(e.value, look, size) || !p_.read(e.value, back, size) || std::memcmp(back, look, size) != 0)
            continue;
        at.push_back(e.value);
        added->push_back(t);
        n++;
    }
    if (!at.empty())
        note_writes(at, size, r_.class_name(obj) + " " + r_.object_name(obj));
    return n;
}

bool Looks::same(const Target &t, const uint8_t *a, const uint8_t *b)
{
    if (t.entry || t.nested)
        return t.size >= looks::NAMES_SIZE &&
               std::memcmp(a + t.size - looks::NAMES_SIZE, b + t.size - looks::NAMES_SIZE, looks::NAMES_SIZE) == 0;
    return std::memcmp(a, b, t.size) == 0;
}

bool Looks::names_of(const std::string &path, uint8_t *out)
{
    std::string package, asset;
    uint64_t pkg = 0, name = 0;
    if (!split_path(path, &package, &asset) || !fname(package, &pkg) || !fname(asset, &name))
        return false;
    std::memcpy(out, &pkg, 8);
    std::memcpy(out + 8, &name, 8);
    return true;
}

bool Looks::soft_shape(const Write &w, Shape *s, std::string *why)
{
    s->soft = true;
    for (const auto &[from, to] : w.soft_paths) {
        std::array<uint8_t, looks::NAMES_SIZE> stock{}, look{};
        if (!names_of(from, stock.data()) || !names_of(to, look.data())) {
            *why = "Conv_StringToName did not answer for " + from + " or " + to;
            return false;
        }
        s->swaps[stock] = look;
    }
    return true;
}

bool Looks::soft_targets(size_t w, const Shape &s, uintptr_t obj, int32_t index, std::vector<Target> *out,
                         std::set<std::array<uint8_t, looks::NAMES_SIZE>> *found, std::string *why) const
{
    std::vector<SoftRef> refs;
    if (!r_.soft_refs(r_.class_of(obj), obj, &refs)) {
        *why = r_.class_name(obj) + " " + r_.object_name(obj) + " does not read as the walk knows it (" +
               std::to_string(refs.size()) + " soft references before it stopped)";
        return false;
    }
    for (const auto &ref : refs) {
        std::array<uint8_t, looks::NAMES_SIZE> names{};
        int32_t sub = -1;
        if (!p_.read(ref.names, names.data(), names.size()) || !p_.get(ref.names + ue::SOFT_PATH_SUBPATH_NUM, &sub) || sub != 0)
            continue;
        auto it = s.swaps.find(names);
        if (it == s.swaps.end())
            continue;
        Target t;
        t.nested = true;
        t.object = obj;
        t.index = index;
        t.serial = r_.item_serial(index);
        t.cls = r_.class_name(obj);
        t.write = w;
        t.address = ref.at;
        t.size = static_cast<uint32_t>(ref.names - ref.at) + looks::NAMES_SIZE;
        if (t.size > looks::TARGET_MAX || !p_.read(t.address, t.stock, t.size))
            continue;
        std::memcpy(t.look + t.size - looks::NAMES_SIZE, it->second.data(), looks::NAMES_SIZE);
        if (found)
            found->insert(names);
        out->push_back(t);
    }
    return true;
}

size_t Looks::follow_soft(size_t w, uintptr_t obj, int32_t index, std::map<uintptr_t, size_t> &known, std::vector<Target> *added,
                          size_t *rewrote)
{
    crash::Writing writing("car looks");
    Shape &s = shapes_[w];
    if (path_name(r_, obj) != writes_[w].object)
        return 0;
    if (!s.walked.insert({obj, fingerprint(obj, index)}).second)
        return 0;
    std::vector<Target> found;
    std::string why;
    if (!soft_targets(w, s, obj, index, &found, nullptr, &why)) {
        note("follow: " + writes_[w].object + " (index " + std::to_string(index) + ") is not written: " + why);
        return 0;
    }
    size_t n = 0;
    for (const auto &t : found) {
        auto k = known.find(t.address);
        if (k != known.end()) {
            Target &old = targets_[k->second];
            if (old.object == obj && old.serial == t.serial) {
                if (p_.write(t.address, old.look, old.size))
                    (*rewrote)++;
                continue;
            }
            old.address = 0;
        }
        uint8_t back[looks::TARGET_MAX] = {};
        if (!p_.write(t.address, t.look, t.size) || !p_.read(t.address, back, t.size) || std::memcmp(back, t.look, t.size) != 0)
            continue;
        added->push_back(t);
        n++;
    }
    note("follow: " + writes_[w].object + " (index " + std::to_string(index) + ") is a copy not seen before: " +
         std::to_string(n) + " of its " + std::to_string(found.size()) + " stock soft path(s) get the season paths");
    return n;
}

bool Looks::nested_live(const Target &t, std::map<uintptr_t, std::set<std::pair<uintptr_t, uint32_t>>> *cache) const
{
    if (!t.nested || t.index < 0 || r_.object(t.index) != t.object || dying(t.object, t.index))
        return false;
    auto it = cache->find(t.object);
    if (it == cache->end()) {
        std::vector<SoftRef> refs;
        std::set<std::pair<uintptr_t, uint32_t>> at;
        if (r_.soft_refs(r_.class_of(t.object), t.object, &refs))
            for (const auto &ref : refs)
                at.insert({ref.at, static_cast<uint32_t>(ref.names - ref.at) + looks::NAMES_SIZE});
        it = cache->emplace(t.object, std::move(at)).first;
    }
    return it->second.count({t.address, t.size}) != 0;
}

void Looks::note(const std::string &line) const
{
    if (log_)
        log_("career.looks pending: " + line);
}

void Looks::trace_load(const std::string &line) const
{
    if (tracing_)
        note("first car load: " + line);
}

void Looks::note_writes(const std::vector<uintptr_t> &at, uint32_t size, const std::string &where)
{
    for (size_t i = 0; i < at.size() && write_lines_ <= WRITE_LINES; i += WRITE_ADDRESSES) {
        if (write_lines_++ == WRITE_LINES) {
            note("more car look writes follow; their addresses are not logged again this session");
            return;
        }
        std::string list;
        for (size_t j = i; j < at.size() && j < i + WRITE_ADDRESSES; j++)
            list += " 0x" + hex(at[j]);
        note("wrote " + std::to_string(size) + " bytes at" + list + " (" + where + ")");
    }
}

Status Looks::apply(std::string_view json, std::string *result)
{
    swofty::json::Error err;
    const swofty::json::Value in = swofty::json::parse(json, &err);
    std::vector<Write> writes;
    bool gate = false;
    Status st = parse(in, &writes, &gate);
    if (!st.ok())
        return st;
    if (std::string paused = pause_ ? pause_() : std::string(); !paused.empty()) {
        if (pending_)
            drop("career.looks is paused");
        return Status::refused("career.looks is paused: " + paused);
    }
    if (in["follow"].as_bool()) {
        if (pending_)
            drop("replaced by a following set");
        return apply_now(in, std::move(writes), gate, true, result);
    }
    Census c = census(writes, gate);
    bool session = in_session();
    if (c.blocking == 0 && !session) {
        if (pending_)
            drop("replaced by an immediate set");
        return apply_now(in, std::move(writes), gate, false, result);
    }
    if (pending_)
        drop("replaced by set " + std::string(in["set"].as_string()));
    pending_ = true;
    pending_json_ = std::string(json);
    pending_set_ = std::string(in["set"].as_string());
    pending_writes_ = std::move(writes);
    pending_gate_ = gate;
    pending_at_ms_ = 0;
    last_check_ms_ = last_census_ms_ = 0;
    check_ms_ = looks::CHECK_MS;
    min_alive_ = c.blocking + (session ? 1 : 0);
    state_ = "pending";
    reason_.clear();
    swofty::json::Object o;
    o["pending"] = true;
    o["set"] = pending_set_;
    o["alive"] = static_cast<int64_t>(c.blocking);
    o["session"] = session;
    *result = swofty::json::dump(swofty::json::Value(std::move(o)));
    note("set " + pending_set_ + " waits for no cars (gate " + (gate ? looks::GATE_CARS : "all") +
         (session ? ", session loaded" : "") + "): " + census_text(c));
    return Status::good();
}

void Looks::drop(const std::string &why)
{
    if (!pending_)
        return;
    note("dropped set " + pending_set_ + ": " + why);
    state_ = "cancelled";
    reason_ = why;
    pending_ = false;
    pending_json_.clear();
    pending_writes_.clear();
}

void Looks::tick(int64_t now_ms)
{
    if (!pending_) {
        if (following())
            follow_pass(now_ms);
        return;
    }
    if (!pending_at_ms_)
        pending_at_ms_ = now_ms;
    if (last_check_ms_ && now_ms - last_check_ms_ < check_ms_)
        return;
    last_check_ms_ = now_ms;
    const auto began = std::chrono::steady_clock::now();
    Census cen = census(pending_writes_, pending_gate_);
    size_t alive = cen.blocking + (in_session() ? 1 : 0);
    last_pass_us_ = std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now() - began).count();
    check_ms_ = last_pass_us_ > looks::SLOW_PASS_US ? looks::SLOW_CHECK_MS : looks::CHECK_MS;
    min_alive_ = std::min(min_alive_, alive);
    if (alive == 0) {
        std::string result;
        swofty::json::Error err;
        const swofty::json::Value in = swofty::json::parse(pending_json_, &err);
        std::vector<Write> writes = std::move(pending_writes_);
        std::string set = pending_set_;
        pending_ = false;
        pending_json_.clear();
        Status st = apply_now(in, std::move(writes), pending_gate_, false, &result);
        if (st.ok()) {
            state_ = "applied";
            reason_.clear();
            note("applied set " + set + " at no cars (pass " + std::to_string(last_pass_us_) + " us) " + result);
        } else {
            state_ = "failed";
            reason_ = "apply at no cars: " + text(st);
            note("failed set " + set + ": " + reason_);
        }
        return;
    }
    if (!last_census_ms_ || now_ms - last_census_ms_ >= 1000) {
        last_census_ms_ = now_ms;
        note("census: " + std::to_string(alive) + " alive (min " + std::to_string(min_alive_) + "), pass " +
             std::to_string(last_pass_us_) + " us, check every " + std::to_string(check_ms_) + " ms, gate " +
             (pending_gate_ ? looks::GATE_CARS : "all") + ": " + census_text(cen));
    }
    if (now_ms - pending_at_ms_ >= looks::PENDING_TIMEOUT_MS) {
        std::string set = pending_set_;
        state_ = "expired";
        reason_ = "cars never reached zero (min " + std::to_string(min_alive_) + ")";
        pending_ = false;
        pending_json_.clear();
        pending_writes_.clear();
        note("expired set " + set + ": " + reason_);
    }
}

Status Looks::apply_now(const swofty::json::Value &in, std::vector<Write> writes, bool gate_cars, bool follow,
                        std::string *result)
{
    crash::Writing writing("car looks");
    conv_ = r_.find_function("KismetStringLibrary", "Conv_StringToName");
    conv_cdo_ = r_.find_object("KismetStringLibrary", "Default__KismetStringLibrary");
    load_ = r_.find_function("KismetSystemLibrary", "LoadAsset_Blocking");
    load_cdo_ = r_.find_object("KismetSystemLibrary", "Default__KismetSystemLibrary");
    if (!conv_ || !conv_cdo_ || !load_ || !load_cdo_)
        return Status::unavailable("the game's string and loader functions are not in the object array");

    bool restored_previous = false;
    if (applied_) {
        std::string drift;
        std::vector<std::string> failed;
        restored_previous = true;
        put_back(&drift, &failed);
        if (!failed.empty())
            return Status::failed("the look applied before could not be put back (" + failed.front() +
                                  "); nothing new is written");
    }
    unscanned_hard_ = in["unscanned_hard"].as_bool();
    map_redirect_ = !env_no_redirect_ && (in["map_redirect"].is_null() || in["map_redirect"].as_bool());

    std::vector<uintptr_t> loaded(writes.size(), 0);
    std::string why;
    for (size_t i = 0; i < writes.size(); i++) {
        if (!writes[i].object.empty())
            continue;
        if (r_.find_classes(writes[i].cls).empty() && !writes[i].class_asset.empty() && !load(writes[i].class_asset, &why, false))
            return Status::failed(why);
        if (!(loaded[i] = load(writes[i].asset, &why)))
            return Status::failed(why);
    }

    struct Plan {
        std::vector<uintptr_t> classes;
        std::optional<Property> prop;
        bool soft_ptr = false, hard = false;
    };
    std::vector<Plan> plans(writes.size());
    for (size_t i = 0; i < writes.size(); i++) {
        if (!writes[i].object.empty())
            continue;
        plans[i].classes = r_.find_classes(writes[i].cls);
        if (plans[i].classes.empty())
            return Status::failed("class " + writes[i].cls + " is not in memory (give its class_asset)");
        plans[i].prop = r_.find_property(plans[i].classes[0], writes[i].property);
        if (!plans[i].prop)
            return Status::failed(writes[i].cls + " has no property " + writes[i].property);
        const Property &pr = *plans[i].prop;
        plans[i].soft_ptr = pr.type == "SoftObjectProperty" && pr.size == looks::SOFT_PTR_SIZE;
        bool soft_path =
            pr.type == "StructProperty" && pr.size == looks::PATH_SIZE && r_.object_name(pr.inner) == "SoftObjectPath";
        plans[i].hard = pr.type == "ObjectProperty" && pr.size == 8;
        if (!plans[i].soft_ptr && !soft_path && !plans[i].hard)
            return Status::failed(writes[i].cls + "." + writes[i].property + " is a " + pr.type + " of " +
                                  std::to_string(pr.size) + " bytes, not a soft path, a soft pointer or an object pointer");
    }

    std::map<uintptr_t, uint64_t> mask;
    auto classmask = [&](uintptr_t cls) {
        auto it = mask.find(cls);
        if (it != mask.end())
            return it->second;
        uint64_t m = 0;
        for (size_t i = 0; i < writes.size(); i++)
            if (writes[i].object.empty() &&
                (writes[i].exact ? r_.object_name(cls) == writes[i].cls : r_.derives_from(cls, writes[i].cls)))
                m |= uint64_t(1) << i;
        return mask[cls] = m;
    };
    std::vector<Target> targets;
    int32_t n = r_.count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = r_.object(i);
        uintptr_t cls = r_.class_of(obj);
        if (!obj || !cls)
            continue;
        uint64_t m = classmask(cls);
        if (!m)
            continue;
        if (!(r_.object_flags(obj) & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE)))
            continue;
        for (size_t w = 0; w < writes.size(); w++) {
            if (!(m & (uint64_t(1) << w)))
                continue;
            auto prop = r_.find_property(cls, writes[w].property);
            if (!prop || prop->offset != plans[w].prop->offset || prop->size != plans[w].prop->size)
                return Status::failed(r_.object_name(obj) + " lays " + writes[w].property + " out differently from " +
                                      writes[w].cls);
            Target t;
            t.object = obj;
            t.index = r_.index_of(obj);
            t.serial = r_.item_serial(t.index);
            t.cls = r_.class_name(obj);
            t.write = w;
            t.size = plans[w].hard ? 8 : plans[w].soft_ptr ? looks::SOFT_PTR_PATH + looks::NAMES_SIZE : looks::NAMES_SIZE;
            t.address = obj + prop->offset;
            targets.push_back(t);
        }
    }
    Census before = census(writes, gate_cars);
    if (!follow && (before.blocking != 0 || in_session()))
        return Status::busy(std::string(in_session() ? "a race session is loaded; " : "") + "a car or its parts is alive (" +
                            std::to_string(before.blocking) + "): " + census_text(before));
    for (size_t w = 0; w < writes.size(); w++)
        if (writes[w].object.empty() &&
            std::none_of(targets.begin(), targets.end(), [&](const Target &t) { return t.write == w; }))
            return Status::failed(writes[w].cls + " has no class default object in memory");

    swofty::json::Array stock_log;
    std::vector<Shape> redirected(writes.size());
    size_t redirects = 0;
    for (size_t w = 0; w < writes.size() && map_redirect_; w++) {
        if (!plans[w].hard || !plans[w].prop->inner || !r_.find_soft_map(plans[w].prop->inner))
            continue;
        std::vector<Target> holders, entries;
        for (const auto &t : targets)
            if (t.write == w)
                holders.push_back(t);
        std::string why;
        if (!redirect(writes[w], w, loaded[w], plans[w].prop->inner, holders, &redirected[w], &entries, &why)) {
            note("redirect: " + writes[w].cls + "." + writes[w].property + " is written as an object pointer: " + why);
            redirected[w] = Shape{};
            continue;
        }
        bool clash = false;
        for (const auto &e : entries)
            for (const auto &t : targets)
                clash = clash || (t.entry && t.address == e.address && std::memcmp(t.look, e.look, e.size) != 0);
        if (clash) {
            note("redirect: " + writes[w].cls + "." + writes[w].property + " is written as an object pointer: another write " +
                 "gives the same stock map values other paths");
            redirected[w] = Shape{};
            continue;
        }
        targets.erase(std::remove_if(targets.begin(), targets.end(), [&](const Target &t) { return t.write == w; }),
                      targets.end());
        for (const auto &e : entries)
            if (std::none_of(targets.begin(), targets.end(), [&](const Target &t) { return t.address == e.address; }))
                targets.push_back(e);
        redirects++;
        std::string paths;
        for (const auto &path : redirected[w].stock_paths)
            paths += (paths.empty() ? "" : ", ") + path;
        note("redirect: " + writes[w].cls + "." + writes[w].property + " keeps its stock " + redirected[w].map_class + " (" +
             paths + "); " + std::to_string(entries.size()) + " " + redirected[w].map.name + " value(s) get the soft paths of " +
             writes[w].asset + ", no object pointer is written");
        if (stock_log.size() < 32) {
            swofty::json::Object e;
            e["class"] = writes[w].cls;
            e["property"] = writes[w].property;
            e["stock"] = paths;
            e["look"] = writes[w].asset;
            e["redirect"] = redirected[w].map.name + " (" + std::to_string(entries.size()) + " values)";
            stock_log.push_back(swofty::json::Value(std::move(e)));
        }
    }
    std::vector<Shape> soft(writes.size());
    size_t soft_refs = 0;
    for (size_t w = 0; w < writes.size(); w++) {
        if (writes[w].object.empty())
            continue;
        const Write &x = writes[w];
        Shape &s = soft[w];
        std::string why;
        if (!soft_shape(x, &s, &why))
            return Status::failed(why);
        uintptr_t obj = load(x.object, &why, false);
        int32_t oi = obj ? r_.index_of(obj) : -1;
        if (obj && (oi < 0 || r_.object(oi) != obj || dying(obj, oi))) {
            why = x.object + " is not a live object in its slot";
            obj = 0;
        }
        std::vector<Target> found;
        std::set<std::array<uint8_t, looks::NAMES_SIZE>> matched;
        if (obj) {
            s.object_class = r_.class_name(obj);
            s.walked.insert({obj, fingerprint(obj, oi)});
        }
        if (!obj || !soft_targets(w, s, obj, oi, &found, &matched, &why)) {
            note("soft paths: " + x.object + " is left out: " + why);
            continue;
        }
        size_t refs = 0, missing_n = 0;
        for (const auto &t : found)
            if (std::none_of(targets.begin(), targets.end(), [&](const Target &o) { return o.address == t.address; })) {
                targets.push_back(t);
                refs++;
            }
        soft_refs += refs;
        std::string missing;
        for (const auto &entry : s.swaps)
            if (!matched.count(entry.first) && missing_n++ < 4)
                missing += (missing.empty() ? "" : ", ") + soft_text(r_, entry.first.data());
        if (missing_n > 4)
            missing += ", ...";
        if (!refs) {
            note("soft paths: " + x.object + " (" + s.object_class + ") is left out: none of its " +
                 std::to_string(s.swaps.size()) + " stock paths is referenced in it (" + missing + ")");
            continue;
        }
        note("soft paths: " + x.object + " (" + s.object_class + "): " + std::to_string(refs) + " reference(s) to " +
             std::to_string(matched.size()) + " of " + std::to_string(s.swaps.size()) + " stock paths get the season paths" +
             (missing_n ? "; not referenced: " + missing : std::string()));
        if (stock_log.size() < 32) {
            swofty::json::Object e;
            e["object"] = x.object;
            e["stock"] = std::to_string(matched.size()) + " of " + std::to_string(s.swaps.size()) + " stock paths";
            e["look"] = std::to_string(refs) + " soft references";
            stock_log.push_back(swofty::json::Value(std::move(e)));
        }
    }
    std::vector<char> hooked(writes.size(), 0), by_setup(writes.size(), 0);
    std::array<uint8_t, looks::PATH_SIZE> relay_path{};
    std::vector<std::array<uint8_t, looks::PATH_SIZE>> setup_paths(writes.size());
    std::vector<size_t> relay_writes;
    std::string relay_asset;
    uint32_t relay_offset = 0;
    auto path_of = [&](const std::string &asset, std::array<uint8_t, looks::PATH_SIZE> *out) {
        out->fill(0);
        return names_of(asset, out->data());
    };
    if (relay_hook_ && !env_no_relay_ && (in["setup_relay"].is_null() || in["setup_relay"].as_bool())) {
        size_t chosen = writes.size();
        std::string why;
        for (size_t w = 0; w < writes.size(); w++) {
            bool path = writes[w].property == looks::CAR_DA_PATH && !plans[w].hard && !plans[w].soft_ptr;
            bool hard = writes[w].property == looks::CAR_DA && plans[w].hard;
            if ((!path && !hard) || !r_.derives_from(plans[w].classes[0], looks::CAR_BASE))
                continue;
            relay_writes.push_back(w);
            if (chosen == writes.size() || (path && writes[chosen].property != looks::CAR_DA_PATH))
                chosen = w;
        }
        for (size_t w : relay_writes)
            if (writes[w].asset != writes[chosen].asset)
                why = "the set names two car data assets (" + writes[w].asset + ", " + writes[chosen].asset + ")";
        if (!relay_writes.empty() && why.empty()) {
            relay_asset = writes[chosen].asset;
            auto prop = r_.find_property(plans[chosen].classes[0], looks::CAR_DA_PATH);
            if (!r_.derives_from(r_.class_of(loaded[chosen]), looks::CAR_DA))
                why = relay_asset + " is a " + r_.class_name(loaded[chosen]) + ", not a " + looks::CAR_DA;
            else if (!prop || prop->type != "StructProperty" || prop->size != looks::PATH_SIZE)
                why = writes[chosen].cls + " has no soft path " + looks::CAR_DA_PATH;
            else if (!path_of(relay_asset, &relay_path))
                why = "Conv_StringToName did not answer for " + relay_asset;
            else
                relay_offset = prop->offset;
        }
        if (!relay_writes.empty() && !why.empty()) {
            note("relay: not used (" + why + "); the class defaults are written instead");
            relay_writes.clear();
        }
        for (size_t w : relay_writes) {
            hooked[w] = 1;
            note("relay: " + writes[w].cls + "." + writes[w].property + " is not written: each car's setup loads " + relay_asset +
                 " in place of its own " + looks::CAR_DA_PATH);
        }
    }
    if (setup_hook_ && !env_no_setup_ && (in["setup_materials"].is_null() || in["setup_materials"].as_bool()))
        for (size_t w = 0; w < writes.size(); w++) {
            if (!plans[w].hard || hooked[w] || redirected[w].redirect ||
                !r_.derives_from(plans[w].classes[0], looks::COMPONENT_BASE))
                continue;
            if (!path_of(writes[w].asset, &setup_paths[w]))
                return Status::failed("Conv_StringToName did not answer for " + writes[w].asset);
            hooked[w] = by_setup[w] = 1;
            note("setup: " + writes[w].cls + "." + writes[w].property + " is not written into class defaults: each car's own " +
                 writes[w].cls + " gets " + writes[w].asset + " after its setup");
        }
    targets.erase(std::remove_if(targets.begin(), targets.end(), [&](const Target &t) { return !t.entry && hooked[t.write]; }),
                  targets.end());
    size_t blind_skipped = 0;
    for (auto &t : targets) {
        if (t.entry || t.nested)
            continue;
        if (!p_.read(t.address, t.stock, t.size))
            return Status::failed(t.cls + " does not read");
        const Write &w = writes[t.write];
        if (plans[t.write].hard) {
            uintptr_t stock_obj = 0;
            std::memcpy(&stock_obj, t.stock, 8);
            uintptr_t want = loaded[t.write], have = r_.class_of(want);
            std::string why;
            int32_t wi = r_.index_of(want);
            note("hard pointer " + r_.object_name(t.object) + " (" + t.cls + ") " + w.property + " at 0x" + hex(t.address) +
                 " (holder index " + std::to_string(t.index) + ", item flags 0x" + hex(r_.item_flags(t.index)) + ", cluster " +
                 std::to_string(r_.item_cluster(t.index)) + ") <- " + r_.object_name(want) + " (" + r_.class_name(want) +
                 ", index " + std::to_string(wi) + ", flags 0x" + hex(r_.object_flags(want)) + ", item flags 0x" +
                 hex(r_.item_flags(wi)) + ", cluster " + std::to_string(r_.item_cluster(wi)) + "), stock " +
                 (stock_obj ? r_.object_name(stock_obj) : std::string("(empty)")));
            if (std::string blind; gc_blind(t.index, &blind)) {
                note("hard pointer " + r_.object_name(t.object) + " (" + t.cls + ") " + w.property + " is not written: it " +
                     blind + "; the game loads the set's soft path itself");
                t.address = 0;
                blind_skipped++;
                continue;
            }
            if (pointer_problem(t.object, t.index, want, &why))
                return Status::failed(why + ": " + w.cls + "." + w.property + " on " + r_.object_name(t.object) +
                                      " is not written");
            if (stock_obj) {
                if (have != r_.class_of(stock_obj))
                    return Status::failed(w.asset + " is a " + r_.object_name(have) + ", the stock value of " + w.cls + "." +
                                          w.property + " is a " + r_.class_name(stock_obj) + ": refused");
                t.stock_obj = stock_obj;
                t.stock_index = r_.index_of(stock_obj);
                t.stock_serial = r_.item_serial(t.stock_index);
                t.stock_name = r_.object_name(stock_obj);
                t.stock_class = r_.class_name(stock_obj);
                t.stock_path = path_name(r_, stock_obj);
                if (t.stock_path.empty() || r_.object(t.stock_index) != stock_obj)
                    return Status::failed("the stock value of " + w.cls + "." + w.property + " (" + t.stock_name +
                                          ") has no path or no slot, so it could not be loaded again at the restore: refused");
            } else if (!plans[t.write].prop->inner || !r_.is_subclass(have, plans[t.write].prop->inner)) {
                return Status::failed(w.asset + " is not known to be a " + w.cls + "." + w.property +
                                      "'s class (the stock value is empty): refused");
            }
            std::memcpy(t.look, &want, 8);
        } else if (!names_of(w.asset, t.look + (plans[t.write].soft_ptr ? looks::SOFT_PTR_PATH : 0))) {
            return Status::failed("Conv_StringToName did not answer for " + w.asset);
        }
        if (stock_log.size() < 32) {
            swofty::json::Object e;
            e["class"] = t.cls;
            e["property"] = w.property;
            e["stock"] = plans[t.write].hard ? (t.stock_path.empty() ? std::string("(empty)") : t.stock_path)
                                             : soft_text(r_, t.stock + (plans[t.write].soft_ptr ? looks::SOFT_PTR_PATH : 0));
            e["look"] = w.asset;
            stock_log.push_back(swofty::json::Value(std::move(e)));
        }
    }
    targets.erase(std::remove_if(targets.begin(), targets.end(), [](const Target &t) { return !t.address; }), targets.end());

    for (const auto &t : targets)
        if ((!t.entry && !t.nested && !(r_.object_flags(t.object) & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE))) ||
            t.object != r_.object(t.index))
            return Status::failed(t.cls + " is not a class default object or archetype any more: nothing is written");
    note("census before write: " + census_text(before));

    size_t done = 0;
    bool bad = false;
    for (auto &t : targets) {
        uint8_t back[looks::TARGET_MAX] = {};
        if (!p_.write(t.address, t.look, t.size) || !p_.read(t.address, back, t.size) || std::memcmp(back, t.look, t.size) != 0) {
            bad = true;
            break;
        }
        done++;
    }
    if (bad) {
        std::map<std::string, uintptr_t> reloaded;
        std::string kept;
        for (size_t i = 0; i <= done && i < targets.size(); i++) {
            uint8_t back[looks::TARGET_MAX] = {};
            std::string why;
            if (stock_bytes(targets[i], back, reloaded, &why))
                p_.write(targets[i].address, back, targets[i].size);
            else
                kept += (kept.empty() ? "; not put back: " : ", ") + targets[i].cls + " (" + why + ")";
        }
        return Status::failed("a write did not read back; the " + std::to_string(done) + " before it and it are put back" + kept);
    }
    for (size_t i = 0, end = 0; i < targets.size(); i = end) {
        std::vector<uintptr_t> at;
        for (end = i; end < targets.size() && targets[end].object == targets[i].object && targets[end].size == targets[i].size;
             end++)
            at.push_back(targets[end].address);
        note_writes(at, targets[i].size, targets[i].cls + " " + r_.object_name(targets[i].object));
    }
    applied_ = true;
    load_traces_ = looks::TRACED_LOADS;
    setup_trace_ = true;
    state_ = "applied";
    reason_.clear();
    set_ = std::string(in["set"].as_string());
    writes_ = std::move(writes);
    targets_ = std::move(targets);
    gate_cars_ = gate_cars;
    follow_ = follow;
    live_hard_ = in["live_hard"].as_bool();
    career_seen_ = career_ && career_();
    career_logged_ = false;
    career_null_ms_ = last_follow_census_ms_ = 0;
    follow_unfinished_ = follow_waiting_ = 0;
    seen_.clear();
    slice_.reset();
    cyc_ = Cycle();
    cycle_looked_ = cycle_considered_ = 0;
    follow_added_ = follow_rewritten_ = follow_skipped_ = follow_logged_ = follow_last_logged_ = follow_scrubbed_ = 0;
    follow_values_ = follow_values_logged_ = 0;
    last_follow_ms_ = last_follow_log_ms_ = 0;
    follow_ms_ = looks::FOLLOW_MS;
    trust_pending_ = follow;
    trust_since_ms_ = 0;
    if (follow && applied_cb_)
        applied_cb_();
    shapes_.assign(writes_.size(), Shape{});
    for (size_t w = 0; w < writes_.size(); w++) {
        Shape &s = shapes_[w];
        if (soft[w].soft) {
            s = std::move(soft[w]);
            continue;
        }
        if (redirected[w].redirect)
            s = std::move(redirected[w]);
        s.hard = plans[w].hard;
        s.soft_ptr = plans[w].soft_ptr;
        s.offset = plans[w].prop->offset;
        s.prop_size = plans[w].prop->size;
        s.want_class = plans[w].hard ? plans[w].prop->inner : 0;
        s.size = plans[w].hard ? 8 : plans[w].soft_ptr ? looks::SOFT_PTR_PATH + looks::NAMES_SIZE : looks::NAMES_SIZE;
        s.hooked = hooked[w];
        s.setup = by_setup[w];
        s.path = setup_paths[w];
        if (s.redirect)
            for (const auto &stock_path : s.stock_paths) {
                std::array<uint8_t, looks::PATH_SIZE> soft{};
                if (path_of(stock_path, &soft))
                    s.stock_soft[stock_path] = soft;
            }
        for (const auto &t : targets_)
            if (t.write == w && !t.entry) {
                std::memcpy(s.look, t.look, sizeof s.look);
                break;
            }
        if (s.hard && !s.redirect)
            std::memcpy(s.look, &loaded[w], 8);
        if (s.hard) {
            s.loaded = loaded[w];
            s.loaded_index = r_.index_of(s.loaded);
            s.loaded_serial = r_.item_serial(s.loaded_index);
            s.loaded_name = r_.object_name(s.loaded);
            s.loaded_class = r_.class_name(s.loaded);
        }
    }
    relay_on_ = !relay_writes.empty();
    relay_writes_ = std::move(relay_writes);
    relay_path_ = relay_path;
    relay_asset_ = relay_asset;
    relay_offset_ = relay_offset;
    setup_on_ = std::find(by_setup.begin(), by_setup.end(), 1) != by_setup.end();
    relay_object_ = 0;
    relay_cleared_ = 0;
    relay_loads_ = relay_fallbacks_ = relay_calls_ = relay_skips_ = setups_ = setup_written_ = setup_logged_ = slots_logged_ =
        states_logged_ = resyncs_ = resync_logged_ = dropped_ = reloaded_ = reload_failed_ = wheels_logged_ = liveries_ =
            liveries_logged_ = parts_ = parts_logged_ = 0;
    wheel_watch_.clear();
    livery_watch_.clear();
    livery_materials_.clear();
    livery_done_.clear();
    livery_missing_.clear();
    follow_due_ = false;
    slot_watch_.clear();
    setup_writes_.clear();
    setup_classes_logged_.clear();
    Census after = census(writes_, gate_cars);
    std::string readback = cutscene_readback(after, writes_);
    note("census after write: " + census_text(after));
    note("cutscene car read-back: " + (readback.empty() ? std::string("(no live CutsceneCar_C)") : readback));
    note("pointer check after apply: " + pointer_check());
    swofty::json::Object o;
    o["set"] = set_;
    o["gate"] = gate_cars ? looks::GATE_CARS : "all";
    o["follow"] = follow;
    o["cutscene_readback"] = readback;
    o["writes"] = static_cast<int64_t>(writes_.size());
    o["targets"] = static_cast<int64_t>(targets_.size());
    o["gc_blind_skipped"] = static_cast<int64_t>(blind_skipped);
    o["unscanned_hard"] = unscanned_hard_;
    o["redirected"] = static_cast<int64_t>(redirects);
    o["soft_paths"] = static_cast<int64_t>(soft_refs);
    o["relay"] = relay_on_ ? relay_asset_ : std::string();
    o["setup_writes"] = static_cast<int64_t>(std::count(by_setup.begin(), by_setup.end(), 1));
    o["env"] = env_;
    auto first_gc = r_.first_gc_index();
    o["first_gc_index"] = first_gc ? static_cast<int64_t>(*first_gc) : int64_t(-1);
    o["restored_previous"] = restored_previous;
    o["stock_log"] = swofty::json::Value(std::move(stock_log));
    *result = swofty::json::dump(swofty::json::Value(std::move(o)));
    return Status::good();
}

bool Looks::follow_ready(size_t w)
{
    Shape &s = shapes_[w];
    if (!s.hard)
        return true;
    if (alive(s.loaded, s.loaded_index, s.loaded_serial, s.loaded_name, s.loaded_class) && !dying(s.loaded, s.loaded_index))
        return true;
    std::string why;
    uintptr_t again = load(writes_[w].asset, &why);
    if (!again) {
        note("follow: " + writes_[w].asset + " is not loadable (" + why + ")");
        return false;
    }
    if (dying(again, r_.index_of(again))) {
        note("follow: " + writes_[w].asset + " came back garbage or unreachable; nothing is written with it this pass");
        return false;
    }
    s.loaded = again;
    s.loaded_index = r_.index_of(again);
    s.loaded_serial = r_.item_serial(s.loaded_index);
    s.loaded_name = r_.object_name(again);
    s.loaded_class = r_.class_name(again);
    std::memcpy(s.look, &again, 8);
    for (auto &t : targets_)
        if (t.write == w)
            std::memcpy(t.look, &again, 8);
    return true;
}

void Looks::trust()
{
    if (!trust_pending_)
        return;
    trust_pending_ = false;
    if (trusted_cb_)
        trusted_cb_();
}

Looks::EntryState Looks::entry_state() const
{
    EntryState s;
    for (const auto &t : targets_) {
        if (!t.entry)
            continue;
        s.total++;
        uint8_t now[looks::TARGET_MAX] = {};
        if (!t.address || t.index < 0 || r_.object(t.index) != t.object || r_.item_serial(t.index) != t.serial ||
            !p_.read(t.address, now, t.size)) {
            s.gone++;
            continue;
        }
        (std::memcmp(now + looks::SOFT_PTR_PATH, t.look + looks::SOFT_PTR_PATH, looks::NAMES_SIZE) == 0 ? s.held : s.stale)++;
    }
    return s;
}

void Looks::repair_now(int64_t now_ms)
{
    if (!following() || in_follow_ || (repair_ms_ && now_ms - repair_ms_ < looks::REPAIR_MIN_MS) || (career_ && !career_())) {
        tracing_ = load_traces_ > 0;
        trace_load("follow pass not needed");
        tracing_ = false;
        return;
    }
    repair_ms_ = now_ms;
    const EntryState before = entry_state();
    const int64_t since_pass = last_follow_ms_ ? now_ms - last_follow_ms_ : -1;
    const int64_t since_hitch = last_hitch_ms_ ? now_ms - last_hitch_ms_ : -1;
    const int64_t keep_hitch = last_hitch_ms_;
    last_hitch_ms_ = 0;
    last_follow_ms_ = 0;
    tracing_ = load_traces_ > 0;
    trace_load("follow pass begins");
    follow_pass(now_ms, true);
    trace_load("follow pass done");
    tracing_ = false;
    last_hitch_ms_ = keep_hitch;
    const EntryState after = entry_state();
    note("setup repair: before the first car setup of a burst the season paths were held by " + std::to_string(before.held) +
         " of " + std::to_string(before.total) + " redirected map values (" + std::to_string(before.stale) + " stock, " +
         std::to_string(before.gone) + " gone), after one pass " + std::to_string(after.held) + " of " +
         std::to_string(after.total) + " (" + std::to_string(after.stale) + " stock, " + std::to_string(after.gone) + " gone); " +
         std::to_string(since_pass) + " ms since the last pass, " + std::to_string(since_hitch) +
         " ms since a hitch (-1 none), pass " + std::to_string(last_follow_us_) + " us");
}

void Looks::follow_pass(int64_t now_ms, bool full)
{
    crash::Writing writing("car looks");
    if (in_follow_)
        return;
    struct Busy {
        bool &f;
        explicit Busy(bool &x) : f(x) { f = true; }
        ~Busy() { f = false; }
    } busy(in_follow_);
    if (last_follow_ms_ && now_ms - last_follow_ms_ < follow_ms_ && !follow_due_)
        return;
    if (trust_pending_) {
        if (!trust_since_ms_)
            trust_since_ms_ = now_ms;
        else if (now_ms - trust_since_ms_ >= looks::TRUST_MS)
            trust();
    }
    if (last_hitch_ms_ && now_ms - last_hitch_ms_ < looks::HITCH_HOLD_MS)
        return;
    full = full || follow_due_;
    follow_due_ = false;
    last_follow_ms_ = now_ms;
    last_follow_steady_ms_ = steady_ms();
    const auto began = std::chrono::steady_clock::now();
    if (career_) {
        if (career_()) {
            career_seen_ = true;
            career_null_ms_ = 0;
        } else if (career_seen_) {
            if (!career_null_ms_)
                career_null_ms_ = now_ms;
            if (now_ms - career_null_ms_ >= looks::CAREER_GONE_MS) {
                career_gone();
                return;
            }
        }
    }
    if (career_ && career_()) {
        if (!career_logged_) {
            career_logged_ = true;
            note("pointer check at the first career state: " + pointer_check());
        }
    }
    std::map<uintptr_t, size_t> known;
    for (size_t i = 0; i < targets_.size(); i++)
        known[targets_[i].address] = i;
    std::vector<const Target *> like(writes_.size(), nullptr);
    for (const auto &t : targets_)
        if (!like[t.write] && !t.entry)
            like[t.write] = &t;
    std::vector<int8_t> ready(writes_.size(), -1);
    auto is_ready = [&](size_t w) {
        if (ready[w] < 0)
            ready[w] = shapes_[w].redirect || follow_ready(w) ? 1 : 0;
        return ready[w] == 1;
    };

    std::vector<Target> added;
    size_t live_new = 0, rewrote = 0, skipped = 0, scrubbed = 0, values_new = 0, soft_new = 0;
    std::string sample;
    int32_t n = r_.count();
    if (full)
        slice_.reset();
    const auto range = slice_.next(n, full);
    if (range.first)
        cyc_ = Cycle();
    auto &classes = cyc_.classes;
    size_t &unfinished_n = cyc_.unfinished, &waiting_n = cyc_.waiting;
    size_t &live_looked = cyc_.looked, &live_considered = cyc_.considered;
    auto &seen_now = cyc_.seen_now;
    for (int32_t i = range.begin; i < range.end; i++) {
        uintptr_t obj = r_.object(i);
        uintptr_t cls = r_.class_of(obj);
        if (!obj || !cls)
            continue;
        auto it = classes.find(cls);
        if (it == classes.end()) {
            Match m;
            std::string name = r_.object_name(cls);
            for (size_t w = 0; w < writes_.size(); w++) {
                const Shape &s = shapes_[w];
                if (s.soft) {
                    if (!s.object_class.empty() && name == s.object_class)
                        m.softs.push_back(w);
                    continue;
                }
                if (s.redirect) {
                    if (r_.derives_from(cls, s.map_class))
                        m.redirects.push_back(w);
                    continue;
                }
                if (s.hooked && !s.hard)
                    continue;
                if (writes_[w].exact ? name == writes_[w].cls : r_.derives_from(cls, writes_[w].cls)) {
                    auto prop = r_.find_property(cls, writes_[w].property);
                    if (prop && prop->offset == s.offset && prop->size == s.prop_size) {
                        m.mask |= uint64_t(1) << w;
                        m.props.emplace(w, *prop);
                    }
                }
            }
            m.exempt = gate_cars_ && name == looks::CAR_EXEMPT;
            m.car = r_.derives_from(cls, looks::CAR_BASE);
            it = classes.emplace(cls, std::move(m)).first;
        }
        const Match &m = it->second;
        uint32_t flags = r_.object_flags(obj);
        bool def = flags & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE);
        if (m.car && !def && !dying(obj, i) && !unfinished(obj))
            livery_watch(obj, i);
        if (!m.redirects.empty() && !def && !dying(obj, i) && !unfinished(obj))
            for (size_t w : m.redirects)
                values_new += follow_redirect(w, obj, i, known, &added, &rewrote);
        if (!m.softs.empty() && !def && !dying(obj, i) && !unfinished(obj))
            for (size_t w : m.softs)
                soft_new += follow_soft(w, obj, i, known, &added, &rewrote);
        if (!m.mask)
            continue;
        if (dying(obj, i) || (!def && m.exempt))
            continue;
        if (unfinished(obj)) {
            unfinished_n++;
            continue;
        }
        if (!def) {
            uint64_t print = fingerprint(obj, i);
            seen_now[obj] = print;
            auto before = seen_.find(obj);
            if (before == seen_.end() || before->second != print) {
                waiting_n++;
                continue;
            }
        }
        for (size_t w = 0; w < writes_.size(); w++) {
            if (!(m.mask & (uint64_t(1) << w)))
                continue;
            const Shape &s = shapes_[w];
            const Property &prop = m.props.at(w);
            uintptr_t at = obj + prop.offset;
            uint8_t now[looks::TARGET_MAX] = {};
            if (s.hard) {
                uintptr_t value = 0;
                if (!p_.get(at, &value))
                    continue;
                if (dangling(s, value)) {
                    std::string why;
                    bool put = !s.hooked && (def || live_hard_) && is_ready(w) && !pointer_problem(obj, i, s.loaded, &why);
                    uintptr_t fix = put ? s.loaded : 0;
                    if (p_.write(at, &fix, 8)) {
                        scrubbed++;
                        if (follow_scrubbed_++ < 8)
                            note("follow: " + r_.object_name(obj) + " (" + r_.class_name(obj) + ", index " + std::to_string(i) +
                                 ") " + writes_[w].property + " held 0x" + hex(value) + ", which is not a live " +
                                 r_.object_name(s.want_class) + ": " +
                                 (put ? "the look" : "empty, so the game loads the soft path") + " written instead");
                    }
                    if (!put)
                        continue;
                }
            }
            if (s.hooked)
                continue;
            if ((!def && s.hard && !live_hard_) || (s.hard && gc_blind(i)) || !is_ready(w))
                continue;
            if (!p_.read(at, now, s.size))
                continue;
            bool have = std::memcmp(now, s.look, s.size) == 0;
            auto k = known.find(at);
            if (k != known.end()) {
                Target &t = targets_[k->second];
                if (t.object == obj && t.serial == r_.item_serial(i)) {
                    if (have)
                        continue;
                    std::string why;
                    if (s.hard && pointer_problem(obj, i, s.loaded, &why)) {
                        skipped++;
                        if (follow_skipped_++ < 8)
                            note("follow: " + r_.object_name(obj) + " (" + t.cls + ") " + writes_[w].property +
                                 " not written again: " + why);
                        continue;
                    }
                    if (p_.write(at, s.look, s.size)) {
                        rewrote++;
                        follow_rewritten_++;
                    }
                    continue;
                }
                targets_[k->second].address = 0;
            }
            const Target *model = like[w];
            for (const auto &o : targets_)
                if (o.write == w && !o.entry && o.cls == r_.class_name(obj)) {
                    model = &o;
                    break;
                }
            if (have && !model)
                continue;
            Target t = model ? *model : Target{};
            t.object = obj;
            t.address = at;
            t.index = i;
            t.serial = r_.item_serial(i);
            t.cls = r_.class_name(obj);
            t.write = w;
            t.size = s.size;
            std::memcpy(t.look, s.look, sizeof t.look);
            if (!have) {
                std::memcpy(t.stock, now, sizeof t.stock);
                t.stock_obj = 0;
                t.stock_index = -1;
                t.stock_serial = 0;
                t.stock_name.clear();
                t.stock_class.clear();
                t.stock_path.clear();
                if (s.hard) {
                    uintptr_t value = 0;
                    std::memcpy(&value, now, 8);
                    std::string why;
                    if (value) {
                        t.stock_obj = value;
                        t.stock_index = r_.index_of(value);
                        t.stock_serial = r_.item_serial(t.stock_index);
                        t.stock_name = r_.object_name(value);
                        t.stock_class = r_.class_name(value);
                        t.stock_path = path_name(r_, value);
                        if (t.stock_path.empty() || r_.object(t.stock_index) != value ||
                            r_.class_of(value) != r_.class_of(s.loaded)) {
                            skipped++;
                            continue;
                        }
                    }
                    if (pointer_problem(obj, i, s.loaded, &why)) {
                        skipped++;
                        if (follow_skipped_++ < 8)
                            note("follow: " + r_.object_name(obj) + " (" + t.cls + ") " + writes_[w].property +
                                 " not written: " + why);
                        continue;
                    }
                }
                if (!p_.write(at, s.look, s.size) || !p_.read(at, now, s.size) || std::memcmp(now, s.look, s.size) != 0) {
                    skipped++;
                    continue;
                }
                if (!def)
                    live_new++;
                if (follow_logged_++ < 40)
                    sample += (sample.empty() ? "" : "; ") + r_.object_name(obj) + " (" + t.cls + (def ? ", default" : ", live") +
                              ") " + writes_[w].property + " index " + std::to_string(i);
            }
            added.push_back(std::move(t));
        }
        if (!def) {
            bool counted = false, looked = true;
            for (size_t w = 0; w < writes_.size(); w++) {
                const Shape &s = shapes_[w];
                if (!(m.mask & (uint64_t(1) << w)) || s.hooked || (s.hard && !live_hard_) || ready[w] != 1)
                    continue;
                uint8_t now[looks::TARGET_MAX] = {};
                counted = true;
                looked = looked && p_.read(obj + m.props.at(w).offset, now, s.size) && std::memcmp(now, s.look, s.size) == 0;
            }
            live_considered += counted;
            live_looked += counted && looked;
        }
    }
    const auto scanned = std::chrono::steady_clock::now();
    for (auto &t : added)
        targets_.push_back(std::move(t));
    follow_added_ += added.size();
    if (range.last) {
        seen_ = std::move(cyc_.seen_now);
        follow_assets_seen_ = cyc_.assets;
        std::map<uintptr_t, std::vector<MapEntry>> maps;
        targets_.erase(std::remove_if(targets_.begin(), targets_.end(),
                                      [&](const Target &t) {
                                          return !t.address ||
                                                 (r_.object(t.index) != t.object || r_.item_serial(t.index) != t.serial) ||
                                                 (t.entry && !entry_live(t, &maps));
                                      }),
                       targets_.end());
        follow_unfinished_ = unfinished_n;
        follow_waiting_ = waiting_n;
        cycle_looked_ = live_looked;
        cycle_considered_ = live_considered;
    }
    auto live_assets = [&] {
        std::string text;
        for (uintptr_t a : follow_assets_seen_)
            text += (text.empty() ? "" : ", ") + r_.object_name(a);
        return text.empty() ? std::string("none") : text;
    };
    size_t values = 0;
    for (const auto &t : targets_)
        values += t.entry;
    if (range.last && values < follow_values_ && follow_values_logged_++ < 8)
        note("follow: " + std::to_string(follow_values_ - values) +
             " redirected map value(s) dropped: their stock data asset is gone or built its map again; one the game loads " +
             "again gets the season paths again; live stock data assets now: " + live_assets());
    if (range.last)
        follow_values_ = values;
    log_slots(now_ms);
    log_wheels(now_ms);
    livery_pass(now_ms);
    if (!last_follow_census_ms_ || now_ms - last_follow_census_ms_ >= looks::FOLLOW_LOG_MS) {
        last_follow_census_ms_ = now_ms;
        note("follow: census: " + std::to_string(targets_.size()) + " targets, " + std::to_string(cycle_looked_) + " of " +
             std::to_string(cycle_considered_) + " live objects looked, " + std::to_string(values) +
             " redirected map values in " + std::to_string(follow_assets_seen_.size()) + " stock data assets, " +
             std::to_string(follow_unfinished_) + " objects not finished (flags), " + std::to_string(follow_waiting_) +
             " waiting for a second sighting, skipped " + std::to_string(follow_skipped_) + ", scrubbed " +
             std::to_string(follow_scrubbed_) +
             (relay_on_
                  ? ", relay " + std::to_string(relay_loads_) + " loads (" + std::to_string(relay_fallbacks_) + " stock) of " +
                        std::to_string(relay_calls_) + " calls, " + std::to_string(relay_skips_) + " not served"
                  : std::string()) +
             ", " + std::to_string(setups_) + " car setups, " + std::to_string(liveries_) + " livery copies, " +
             std::to_string(parts_) + " part toggles off" +
             (setup_on_ ? ", " + std::to_string(setup_written_) + " components written" : std::string()) + ", pass " +
             std::to_string(last_follow_us_) + " us, sweep " + std::to_string(slice_.sweep_us()) + " us in " +
             std::to_string(slice_.sweep_slices()) + " slice(s) of " + std::to_string(slice_.chunk()) + " objects, " +
             std::to_string(n) + " objects");
    }
    const auto finished = std::chrono::steady_clock::now();
    last_follow_us_ = std::chrono::duration_cast<std::chrono::microseconds>(finished - began).count();
    slice_.done(range, std::chrono::duration_cast<std::chrono::microseconds>(scanned - began).count(), last_follow_us_);
    follow_ms_ = slice_.interval_ms(range, last_follow_us_);
    if (!sample.empty() || rewrote || scrubbed || values_new || soft_new) {
        note("follow: wrote " + std::to_string(added.size()) + " new target(s) (" + std::to_string(live_new) + " live, " +
             std::to_string(values_new) + " map values" + (soft_new ? ", " + std::to_string(soft_new) + " soft paths" : "") +
             "), wrote " + std::to_string(rewrote) + " again, skipped " + std::to_string(skipped) + ", scrubbed " +
             std::to_string(scrubbed) + ", " + std::to_string(targets_.size()) + " targets, " + std::to_string(cycle_looked_) +
             " of " + std::to_string(cycle_considered_) + " live objects looked, pass " + std::to_string(last_follow_us_) +
             " us: " + sample);
    }
}

bool Looks::entry_live(const Target &t, std::map<uintptr_t, std::vector<MapEntry>> *cache) const
{
    if (!t.entry || t.write >= shapes_.size() || !shapes_[t.write].redirect || r_.object(t.index) != t.object ||
        dying(t.object, t.index))
        return false;
    std::map<uintptr_t, std::vector<MapEntry>> own;
    auto &maps = cache ? *cache : own;
    auto it = maps.find(t.object + shapes_[t.write].map.offset);
    if (it == maps.end()) {
        auto values = r_.map_entries(t.object + shapes_[t.write].map.offset, shapes_[t.write].map);
        it = maps.emplace(t.object + shapes_[t.write].map.offset, values ? std::move(*values) : std::vector<MapEntry>{}).first;
    }
    return std::any_of(it->second.begin(), it->second.end(),
                       [&](const MapEntry &e) { return e.value == t.address && e.key == t.key; });
}

void Looks::set_env(std::string_view env)
{
    env_ = std::string(env);
    env_no_redirect_ = env_no_relay_ = env_no_setup_ = env_drop_stock_ = false;
    size_t at = 0;
    while (at <= env.size()) {
        size_t end = env.find(',', at);
        std::string_view token = env.substr(at, end == std::string_view::npos ? std::string_view::npos : end - at);
        env_no_redirect_ = env_no_redirect_ || token == "noredirect";
        env_no_relay_ = env_no_relay_ || token == "norelay";
        env_no_setup_ = env_no_setup_ || token == "nosetup";
        env_drop_stock_ = env_drop_stock_ || token == "dropstock";
        if (end == std::string_view::npos)
            break;
        at = end + 1;
    }
}

void Looks::set_setup_hooks(bool relay, bool setup, uintptr_t tryload)
{
    relay_hook_ = relay;
    setup_hook_ = setup && tryload;
    tryload_ = tryload;
}

bool Looks::relay_serves(uintptr_t cls) const
{
    std::string name = r_.object_name(cls);
    for (size_t w : relay_writes_)
        if (writes_[w].exact ? name == writes_[w].cls : r_.derives_from(cls, writes_[w].cls))
            return true;
    return false;
}

uintptr_t Looks::car_da_path(uintptr_t path)
{
    const bool traced = load_traces_ > 0 && load_traces_--;
    if (!applied_ || !relay_on_)
        return 0;
    tracing_ = traced;
    trace_load("car checks begin");
    tracing_ = false;
    relay_calls_++;
    uintptr_t actor = path > relay_offset_ ? path - relay_offset_ : 0;
    int32_t i = actor ? r_.index_of(actor) : -1;
    std::string why;
    if (i < 0 || r_.object(i) != actor)
        why = "0x" + hex(actor) + " (the path less " + looks::CAR_DA_PATH + "'s offset 0x" + hex(relay_offset_) +
              ") is not an object in its slot";
    else if (!relay_serves(r_.class_of(actor)))
        why = r_.object_name(actor) + " is a " + r_.class_name(actor) + ", which no relayed write names";
    if (why.empty()) {
        load_traces_ = 0;
        tracing_ = traced;
        log_state("relay", actor);
        resync_known("relay");
        trace_load("car checks done");
        tracing_ = false;
        return reinterpret_cast<uintptr_t>(relay_path_.data());
    }
    if (relay_skips_++ < looks::SETUP_LOG_MAX)
        note("relay: a car data asset load at 0x" + hex(path) + " loads its own path: " + why);
    return 0;
}

bool Looks::car_da_loaded(uintptr_t path, uintptr_t obj)
{
    bool ok = relay_on_ && obj && r_.object(r_.index_of(obj)) == obj && r_.derives_from(r_.class_of(obj), looks::CAR_DA);
    (ok ? relay_loads_ : relay_fallbacks_)++;
    if (ok)
        relay_object_ = obj;
    if (setup_logged_ < looks::SETUP_LOG_MAX || (!ok && relay_fallbacks_ <= looks::SETUP_LOG_MAX)) {
        setup_logged_++;
        uintptr_t actor = path - relay_offset_;
        uint8_t own[looks::NAMES_SIZE] = {};
        p_.read(path, own, sizeof own);
        note("relay: " + r_.object_name(actor) + " (" + r_.class_name(actor) + ") " +
             (ok ? "loads " + relay_asset_ + " (" + r_.object_name(obj) + ", index " + std::to_string(r_.index_of(obj)) + ")"
                 : "got " + (obj ? r_.class_name(obj) + " " + r_.object_name(obj) : std::string("nothing")) + " for " +
                       relay_asset_ + ", so it loads its own " + soft_text(r_, own)));
    }
    return ok;
}

uintptr_t Looks::setup_object(size_t w, std::string *why)
{
    Shape &s = shapes_[w];
    if (alive(s.loaded, s.loaded_index, s.loaded_serial, s.loaded_name, s.loaded_class) && !dying(s.loaded, s.loaded_index))
        return s.loaded;
    uintptr_t got = 0;
    bool called = false;
    if (tryload_) {
        trace_load("setup asset load of " + writes_[w].asset + " begins");
        crash::Step step("setup asset load");
        called = p_.call(tryload_, reinterpret_cast<uintptr_t>(s.path.data()), 0, 0, &got);
        trace_load("setup asset load of " + writes_[w].asset +
                   (!called ? " faulted"
                    : got   ? " returned it"
                            : " returned nothing"));
    }
    if (!called || !got) {
        *why = writes_[w].asset + " is gone and TryLoad did not load it again";
        return 0;
    }
    int32_t i = r_.index_of(got);
    if (r_.object(i) != got || r_.object_name(got) != s.loaded_name || r_.class_name(got) != s.loaded_class) {
        *why = "TryLoad of " + writes_[w].asset + " gave " + r_.class_name(got) + " " + r_.object_name(got);
        return 0;
    }
    s.loaded = got;
    s.loaded_index = i;
    s.loaded_serial = r_.item_serial(i);
    return got;
}

void Looks::car_setup_pre(uintptr_t actor)
{
    crash::Writing writing("car looks");
    drop_stock();
    if (!applied_ || !relay_on_)
        return;
    uintptr_t cls = r_.class_of(actor);
    int32_t ai = r_.index_of(actor);
    if (!cls || ai < 0 || r_.object(ai) != actor || !relay_serves(cls))
        return;
    auto da = r_.find_property(cls, looks::CAR_DA);
    uintptr_t value = 0;
    if (!da || da->size != 8 || !p_.get(actor + da->offset, &value) || !value || value == relay_object_)
        return;
    uintptr_t none = 0;
    if (!p_.write(actor + da->offset, &none, 8))
        return;
    if (relay_cleared_++ < looks::SETUP_LOG_MAX)
        note("relay: " + r_.object_name(actor) + " (" + r_.class_name(actor) + ") had " + path_name(r_, value) +
             " from an earlier setup; cleared so this setup loads " + relay_asset_);
}

void Looks::car_setup(uintptr_t actor)
{
    crash::Writing writing("car looks");
    if (!applied_)
        return;
    uintptr_t cls = r_.class_of(actor);
    int32_t ai = r_.index_of(actor);
    if (!cls || ai < 0 || r_.object(ai) != actor || !r_.derives_from(cls, looks::CAR_BASE))
        return;
    setups_++;
    log_state("setup", actor);
    resync_known("setup");
    if (slot_watch_.size() < looks::SLOT_WATCH_MAX && slots_logged_ < looks::SLOT_LOG_MAX)
        slot_watch_.push_back({actor, ai, r_.item_serial(ai), 0});
    if (wheel_watch_.size() < looks::SLOT_WATCH_MAX && wheels_logged_ < looks::WHEEL_LOG_MAX)
        for (int64_t delay : {looks::WHEEL_DELAY_SHORT_MS, looks::SLOT_DELAY_MS})
            wheel_watch_.push_back({actor, ai, r_.item_serial(ai), 0, delay});
    livery_watch(actor, ai);
    std::string line;
    if (setup_logged_ < looks::SETUP_LOG_MAX) {
        auto da = r_.find_property(cls, looks::CAR_DA);
        uintptr_t value = 0;
        if (da && da->size == 8 && p_.get(actor + da->offset, &value))
            line += std::string("; ") + looks::CAR_DA + " " + (value ? path_name(r_, value) : std::string("(empty)"));
        if (follow_) {
            const EntryState s = entry_state();
            line += "; livery maps at setup: " + std::to_string(s.held) + " season, " + std::to_string(s.stale) + " stock, " +
                    std::to_string(s.gone) + " gone of " + std::to_string(s.total);
        }
    }
    if (!setup_on_) {
        if (!line.empty()) {
            setup_logged_++;
            note("setup: " + r_.object_name(actor) + " (" + r_.object_name(cls) + ")" + line);
        }
        return;
    }
    const bool traced = std::exchange(setup_trace_, false);
    size_t found = 0;
    for (const auto &prop : r_.object_properties(cls)) {
        if (!prop.inner)
            continue;
        std::string inner = r_.object_name(prop.inner);
        for (size_t w = 0; w < writes_.size(); w++) {
            const Shape &s = shapes_[w];
            if (!s.setup || !(writes_[w].exact ? inner == writes_[w].cls : r_.derives_from(prop.inner, writes_[w].cls)))
                continue;
            uintptr_t comp = 0;
            if (!p_.get(actor + prop.offset, &comp) || !comp)
                continue;
            int32_t ci = r_.index_of(comp);
            uintptr_t ccls = r_.class_of(comp);
            if (ci < 0 || r_.object(ci) != comp || !ccls || dying(comp, ci) ||
                !(writes_[w].exact ? r_.object_name(ccls) == writes_[w].cls : r_.derives_from(ccls, writes_[w].cls)))
                continue;
            auto own = r_.find_property(ccls, writes_[w].property);
            uintptr_t at = comp + (own ? own->offset : 0), stock = 0;
            if (!own || own->offset != s.offset || own->size != 8 || !p_.get(at, &stock))
                continue;
            found++;
            std::string why;
            tracing_ = traced;
            uintptr_t look = setup_object(w, &why);
            tracing_ = false;
            if (look && stock == look)
                continue;
            uintptr_t back = 0;
            if (look && !gc_blind(ci, &why) && !pointer_problem(comp, ci, look, &why) &&
                !(p_.write(at, &look, 8) && p_.get(at, &back) && back == look))
                why = "the write did not read back";
            if (!why.empty()) {
                line += "; " + r_.object_name(comp) + " " + writes_[w].property + " not written: " + why;
                continue;
            }
            if (setup_writes_.size() >= looks::SETUP_WRITES_MAX)
                setup_writes_.erase(std::remove_if(setup_writes_.begin(), setup_writes_.end(),
                                                   [&](const SetupWrite &x) {
                                                       return r_.object(x.index) != x.object ||
                                                              fingerprint(x.object, x.index) != x.print;
                                                   }),
                                    setup_writes_.end());
            if (setup_writes_.size() < looks::SETUP_WRITES_MAX)
                setup_writes_.push_back({comp, at, stock, look, ci, fingerprint(comp, ci), w});
            setup_written_++;
            line += "; " + r_.object_name(comp) + " " + writes_[w].property + " " +
                    (stock ? r_.object_name(stock) : std::string("(empty)")) + " -> " + r_.object_name(look);
        }
    }
    std::string name = r_.object_name(cls);
    if (!found && setup_classes_logged_.insert(name).second)
        note("setup: " + name + " has no component of a setup write's class; its cars keep their own materials");
    if (!line.empty() && setup_logged_ < looks::SETUP_LOG_MAX) {
        setup_logged_++;
        note("setup: " + r_.object_name(actor) + " (" + name + ")" + line);
    }
}

int64_t Looks::steady_ms()
{
    return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

std::string Looks::map_state() const
{
    std::string text;
    size_t gone = 0;
    for (uintptr_t a : follow_assets_seen_) {
        int32_t ai = r_.index_of(a);
        if (ai < 0 || r_.object(ai) != a || dying(a, ai)) {
            gone++;
            continue;
        }
        std::string path = path_name(r_, a);
        for (size_t w = 0; w < shapes_.size(); w++) {
            const Shape &s = shapes_[w];
            if (!s.redirect || !s.stock_paths.count(path))
                continue;
            auto values = r_.map_entries(a + s.map.offset, s.map);
            size_t held = 0, total = 0;
            for (const auto &e : values ? *values : std::vector<MapEntry>{}) {
                auto it = s.entries.find(e.key);
                if (it == s.entries.end())
                    continue;
                uint8_t now[looks::NAMES_SIZE] = {};
                total++;
                held += p_.read(e.value + looks::SOFT_PTR_PATH, now, sizeof now) &&
                        std::memcmp(now, it->second.data(), sizeof now) == 0;
            }
            text += (text.empty() ? "" : ", ") + r_.object_name(a) + " " + std::to_string(held) + "/" + std::to_string(total);
        }
    }
    return (text.empty() ? std::string("no stock data asset known") : text) + (gone ? ", " + std::to_string(gone) + " gone" : "");
}

void Looks::log_state(const char *at, uintptr_t actor)
{
    if (states_logged_ >= looks::STATE_LOG_MAX)
        return;
    states_logged_++;
    int64_t since = last_follow_steady_ms_ ? steady_ms() - last_follow_steady_ms_ : -1;
    note(std::string("state at ") + at + ": " + r_.object_name(actor) + " (" + r_.class_name(actor) +
         "), season values held: " + map_state() + "; " + std::to_string(since) + " ms since the last follow pass");
}

void Looks::resync_known(const char *at)
{
    if (!applied_)
        return;
    std::map<uintptr_t, size_t> known;
    for (size_t i = 0; i < targets_.size(); i++)
        known[targets_[i].address] = i;
    std::vector<Target> added;
    size_t rewrote = 0, gone = 0;
    std::vector<uintptr_t> assets(follow_assets_seen_.begin(), follow_assets_seen_.end());
    for (uintptr_t a : assets) {
        int32_t ai = r_.index_of(a);
        if (ai < 0 || r_.object(ai) != a || dying(a, ai)) {
            gone++;
            continue;
        }
        for (size_t w = 0; w < shapes_.size(); w++)
            if (shapes_[w].redirect)
                follow_redirect(w, a, ai, known, &added, &rewrote);
    }
    size_t failed = 0;
    size_t reloaded = reload_stock(known, &added, &rewrote, &failed);
    size_t wrote = added.size();
    for (auto &t : added)
        targets_.push_back(std::move(t));
    follow_added_ += wrote;
    if (gone || failed)
        follow_due_ = true;
    if ((wrote || rewrote || gone || reloaded || failed) && resync_logged_++ < looks::RESYNC_LOG_MAX)
        note(std::string("resync at ") + at + ": wrote " + std::to_string(wrote) + " new map value(s), " +
             std::to_string(rewrote) + " again; " + std::to_string(gone) + " stock data asset(s) gone, " +
             std::to_string(reloaded) + " loaded again by path" +
             (failed ? ", " + std::to_string(failed) + " not loadable, the next follow pass looks for them" : ""));
    resyncs_ += wrote + rewrote;
}

size_t Looks::reload_stock(std::map<uintptr_t, size_t> &known, std::vector<Target> *added, size_t *rewrote, size_t *failed)
{
    if (!tryload_)
        return 0;
    size_t reloaded = 0;
    for (size_t w = 0; w < shapes_.size(); w++) {
        Shape &s = shapes_[w];
        if (!s.redirect)
            continue;
        for (const auto &[path, soft] : s.stock_soft) {
            bool have = false;
            for (uintptr_t a : follow_assets_seen_) {
                int32_t ai = r_.index_of(a);
                if (ai >= 0 && r_.object(ai) == a && !dying(a, ai) && path_name(r_, a) == path) {
                    have = true;
                    break;
                }
            }
            if (have)
                continue;
            uintptr_t got = 0;
            trace_load("stock asset load of " + path + " begins");
            bool called = false;
            {
                crash::Step step("stock asset load");
                called = p_.call(tryload_, reinterpret_cast<uintptr_t>(soft.data()), 0, 0, &got);
            }
            trace_load("stock asset load of " + path + (!called ? " faulted" : got ? " returned it" : " returned nothing"));
            if (!called || !got) {
                (*failed)++;
                continue;
            }
            int32_t gi = r_.index_of(got);
            if (gi < 0 || r_.object(gi) != got || dying(got, gi) || path_name(r_, got) != path ||
                r_.class_name(got) != s.map_class) {
                (*failed)++;
                continue;
            }
            for (size_t v = 0; v < shapes_.size(); v++)
                if (shapes_[v].redirect)
                    follow_redirect(v, got, gi, known, added, rewrote);
            reloaded++;
        }
    }
    reloaded_ += reloaded;
    reload_failed_ += *failed;
    return reloaded;
}

void Looks::drop_stock()
{
    crash::Writing writing("car looks");
    if (!env_drop_stock_ || !applied_)
        return;
    size_t put = 0;
    for (auto &t : targets_) {
        if (!t.entry || !t.address)
            continue;
        uint8_t now[looks::TARGET_MAX] = {};
        if (p_.read(t.address, now, t.size) && p_.write(t.address, t.stock, t.size))
            put++;
    }
    targets_.erase(std::remove_if(targets_.begin(), targets_.end(), [](const Target &t) { return t.entry; }), targets_.end());
    follow_assets_seen_.clear();
    follow_values_ = 0;
    dropped_++;
    if (dropped_ <= looks::SETUP_LOG_MAX)
        note("dropstock: " + std::to_string(put) +
             " redirected map value(s) given their stock paths back and the stock data "
             "assets forgotten before this car's setup, as if the game had loaded them again");
}

std::string Looks::material_text(uintptr_t material) const
{
    if (!material)
        return "(empty)";
    int32_t mi = r_.index_of(material);
    if (mi < 0 || r_.object(mi) != material || dying(material, mi))
        return "(dangling)";
    std::string text = r_.object_name(material) + " (" + r_.class_name(material) + ")";
    std::string path = path_name(r_, material);
    uintptr_t at = material;
    for (int depth = 0; path.empty() && depth < 4; depth++) {
        auto parent = r_.find_property(r_.class_of(at), "Parent");
        uintptr_t next = 0;
        if (!parent || parent->size != 8 || !p_.get(at + parent->offset, &next) || !next)
            break;
        int32_t ni = r_.index_of(next);
        if (ni < 0 || r_.object(ni) != next)
            break;
        at = next;
        path = path_name(r_, at);
        text += " <- " + (path.empty() ? r_.object_name(at) : path);
    }
    if (!path.empty() && at == material)
        text += " " + path;
    std::string kind = "stock";
    if (path.empty())
        kind = "unknown";
    else if (path.find("Shared") != std::string::npos && path.rfind(looks::ASSET_ROOT, 0) == 0)
        kind = "PLACEHOLDER";
    else if (path.rfind(looks::ASSET_ROOT, 0) == 0)
        kind = "season";
    return text + " [" + kind + "]";
}

std::vector<Looks::Slot> Looks::mesh_slots(uintptr_t comp, uintptr_t ccls) const
{
    std::vector<Slot> slots;
    for (const char *mesh_prop : {"SkeletalMesh", "SkinnedAsset", "StaticMesh"}) {
        auto mp = r_.find_property(ccls, mesh_prop);
        uintptr_t mesh = 0;
        if (!mp || mp->size != 8 || !p_.get(comp + mp->offset, &mesh) || !mesh)
            continue;
        int32_t mei = r_.index_of(mesh);
        if (mei < 0 || r_.object(mei) != mesh)
            continue;
        auto ms = r_.find_property(r_.class_of(mesh), "Materials");
        if (!ms)
            ms = r_.find_property(r_.class_of(mesh), "StaticMaterials");
        uint32_t stride = 0;
        if (ms && ms->size == 16 && ms->inner)
            p_.get(ms->inner + ue::PROP_ELEMENT_SIZE, &stride);
        uintptr_t data = 0;
        int32_t num = 0;
        if (stride >= 16 && stride <= 256 && p_.get(mesh + ms->offset, &data) && p_.get(mesh + ms->offset + 8, &num) && data)
            for (int32_t k = 0; k < num && k < int32_t(looks::SLOT_ARRAY_MAX); k++) {
                Slot slot;
                p_.get(data + uintptr_t(stride) * k, &slot.mesh);
                slot.named = p_.read(data + uintptr_t(stride) * k + 8, reinterpret_cast<uint8_t *>(slot.name), sizeof slot.name);
                slots.push_back(slot);
            }
        break;
    }
    if (auto o = r_.find_property(ccls, "OverrideMaterials"); o && o->size == 16) {
        uintptr_t data = 0;
        int32_t num = 0;
        if (p_.get(comp + o->offset, &data) && p_.get(comp + o->offset + 8, &num) && data && num > 0)
            for (int32_t k = 0; k < num && k < int32_t(looks::SLOT_ARRAY_MAX); k++) {
                if (size_t(k) >= slots.size())
                    slots.emplace_back();
                p_.get(data + 8 * k, &slots[k].set);
            }
    }
    return slots;
}

std::string Looks::component_slots(uintptr_t comp, uintptr_t ccls) const
{
    std::string out;
    auto slots = mesh_slots(comp, ccls);
    for (size_t k = 0; k < slots.size(); k++) {
        const Slot &s = slots[k];
        out += "; " + r_.object_name(comp) + " slot " + std::to_string(k) + " " +
               (s.named ? r_.name(s.name[0], s.name[1]) : std::to_string(k)) + (s.set ? " set " : " mesh ") +
               material_text(s.set ? s.set : s.mesh);
    }
    if (slots.empty())
        out += "; " + r_.object_name(comp) + " has no material slots that read";
    return out;
}

std::string Looks::car_slots(uintptr_t actor) const
{
    std::string out;
    for (const auto &prop : r_.object_properties(r_.class_of(actor))) {
        uintptr_t comp = 0;
        if (!p_.get(actor + prop.offset, &comp) || !comp)
            continue;
        int32_t ci = r_.index_of(comp);
        uintptr_t ccls = r_.class_of(comp);
        if (ci < 0 || r_.object(ci) != comp || !ccls || !r_.derives_from(ccls, "MeshComponent"))
            continue;
        out += component_slots(comp, ccls);
    }
    return out;
}

std::string Looks::bool_text(uintptr_t obj, uintptr_t cls, const char *name) const
{
    auto prop = r_.find_property(cls, name);
    if (!prop || !prop->field)
        return std::string(name) + "=?";
    uint8_t layout[4] = {};
    uint8_t byte = 0;
    if (!p_.read(prop->field + 0x78, layout, sizeof layout) || !p_.read(obj + prop->offset + layout[1], &byte, 1))
        return std::string(name) + "=?";
    char raw[16];
    std::snprintf(raw, sizeof raw, "%02x/%02x", byte, layout[3]);
    return std::string(name) + "=" + (layout[3] ? ((byte & layout[3]) ? "1" : "0") : "?") + " (byte/mask " + raw + ")";
}

std::string Looks::vector_text(uintptr_t at) const
{
    double v[3] = {};
    if (!p_.read(at, reinterpret_cast<uint8_t *>(v), sizeof v))
        return "(unread)";
    char text[96];
    std::snprintf(text, sizeof text, "(%.1f, %.1f, %.1f)", v[0], v[1], v[2]);
    return text;
}

std::string Looks::wheel_state(uintptr_t actor) const
{
    uintptr_t cls = r_.class_of(actor);
    auto wp = r_.find_property(cls, looks::CAR_WHEELS);
    if (!wp || wp->size != 16)
        return "; no " + std::string(looks::CAR_WHEELS) + " array on " + r_.class_name(actor);
    uintptr_t data = 0;
    int32_t num = 0;
    if (!p_.get(actor + wp->offset, &data) || !p_.get(actor + wp->offset + 8, &num) || !data || num <= 0)
        return "; " + std::string(looks::CAR_WHEELS) + " is empty (num " + std::to_string(num) + ")";
    std::string out = "; " + std::to_string(num) + " wheel actor(s)";
    for (int32_t k = 0; k < num && k < int32_t(looks::WHEEL_MAX); k++) {
        uintptr_t w = 0;
        if (!p_.get(data + 8 * k, &w) || !w) {
            out += "; wheel " + std::to_string(k) + " null";
            continue;
        }
        int32_t wi = r_.index_of(w);
        uintptr_t wcls = r_.class_of(w);
        if (wi < 0 || r_.object(wi) != w || !wcls || dying(w, wi)) {
            out += "; wheel " + std::to_string(k) + " dangling";
            continue;
        }
        out += "; wheel " + std::to_string(k) + " " + r_.object_name(w) + " (" + r_.class_name(w) + ") " +
               bool_text(w, wcls, "bHidden");
        if (auto root = r_.find_property(wcls, "RootComponent"); root && root->size == 8) {
            uintptr_t rc = 0;
            if (p_.get(w + root->offset, &rc) && rc) {
                uintptr_t rcls = r_.class_of(rc);
                auto loc = r_.find_property(rcls, "RelativeLocation");
                auto parent = r_.find_property(rcls, "AttachParent");
                uintptr_t pp = 0;
                if (parent && parent->size == 8)
                    p_.get(rc + parent->offset, &pp);
                out += std::string(" root ") + r_.object_name(rc) + " " +
                       (loc ? "RelativeLocation " + vector_text(rc + loc->offset) : "no RelativeLocation") +
                       (pp ? " attached to " + r_.object_name(pp) : " not attached") + " " + bool_text(rc, rcls, "bVisible");
            } else
                out += " no root";
        }
        for (const char *name : {"TyreMeshComponent", "BlurMeshComponent"}) {
            auto cp = r_.find_property(wcls, name);
            uintptr_t comp = 0;
            if (!cp || cp->size != 8 || !p_.get(w + cp->offset, &comp) || !comp) {
                out += std::string("; ") + name + " null";
                continue;
            }
            int32_t ci = r_.index_of(comp);
            uintptr_t ccls = r_.class_of(comp);
            if (ci < 0 || r_.object(ci) != comp || !ccls) {
                out += std::string("; ") + name + " dangling";
                continue;
            }
            out += std::string("; ") + name + " " + bool_text(comp, ccls, "bVisible") + " " +
                   bool_text(comp, ccls, "bHiddenInGame") + component_slots(comp, ccls);
        }
        if (auto tm = r_.find_property(wcls, "TeamTyreMaterialInstance"); tm && tm->size == 8) {
            uintptr_t m = 0;
            p_.get(w + tm->offset, &m);
            out += "; TeamTyreMaterialInstance " + material_text(m);
        }
    }
    return out;
}

void Looks::log_wheels(int64_t now_ms)
{
    if (wheel_watch_.empty())
        return;
    std::vector<WheelWatch> keep;
    for (auto &w : wheel_watch_) {
        if (!w.due_ms)
            w.due_ms = now_ms + w.delay_ms;
        if (now_ms < w.due_ms) {
            keep.push_back(w);
            continue;
        }
        if (wheels_logged_ >= looks::WHEEL_LOG_MAX || r_.object(w.index) != w.actor || r_.item_serial(w.index) != w.serial ||
            dying(w.actor, w.index))
            continue;
        wheels_logged_++;
        std::string root;
        if (auto rp = r_.find_property(r_.class_of(w.actor), "RootComponent"); rp && rp->size == 8) {
            uintptr_t rc = 0;
            if (p_.get(w.actor + rp->offset, &rc) && rc)
                if (auto loc = r_.find_property(r_.class_of(rc), "RelativeLocation"))
                    root = "; car root " + vector_text(rc + loc->offset);
        }
        note("wheels +" + std::to_string(w.delay_ms) + " ms: " + r_.object_name(w.actor) + " (" + r_.class_name(w.actor) + ")" +
             root + wheel_state(w.actor));
    }
    wheel_watch_ = std::move(keep);
}

void Looks::livery_watch(uintptr_t actor, int32_t index)
{
    if (!follow_ || livery_watch_.size() >= looks::LIVERY_WATCH_MAX)
        return;
    uint64_t print = fingerprint(actor, index);
    if (std::none_of(livery_watch_.begin(), livery_watch_.end(),
                     [&](const LiveryWatch &w) { return w.actor == actor && w.print == print; }))
        livery_watch_.push_back({actor, index, r_.item_serial(index), print, 0});
}

uint8_t Looks::livery_car_team(uintptr_t actor, uintptr_t cls) const
{
    uint8_t team = 0xff;
    auto data = r_.find_property(cls, looks::LIVERY_CAR_DATA);
    auto field = data && data->inner ? r_.find_property(data->inner, looks::LIVERY_CAR_TEAM) : std::nullopt;
    if (field && field->size == 1 && field->offset < data->size)
        p_.get(actor + data->offset + field->offset, &team);
    return team;
}

uintptr_t Looks::livery_held(uintptr_t ctl, uintptr_t ccls, const char *name) const
{
    auto prop = r_.find_property(ccls, name);
    uintptr_t held = 0;
    if (!prop || prop->size != 8 || !p_.get(ctl + prop->offset, &held) || !held)
        return 0;
    int32_t hi = r_.index_of(held);
    uintptr_t outer = r_.outer_of(held);
    if (hi < 0 || r_.object(hi) != held || dying(held, hi) || !outer || !r_.derives_from(r_.class_of(held), "MaterialInstance") ||
        r_.object_name(outer).rfind(looks::ASSET_ROOT, 0) != 0)
        return 0;
    return held;
}

uintptr_t Looks::livery_material(size_t w, uint8_t team, std::string *why)
{
    auto &cached = livery_materials_[{w, team}];
    if (cached.object && r_.object(cached.index) == cached.object && fingerprint(cached.object, cached.index) == cached.print &&
        !dying(cached.object, cached.index))
        return cached.object;
    cached = {};
    auto it = shapes_[w].entries.find(team);
    if (it == shapes_[w].entries.end()) {
        *why = writes_[w].asset + " has no material for team " + std::to_string(team);
        return 0;
    }
    std::string path = soft_text(r_, it->second.data());
    if (path.rfind(looks::ASSET_ROOT, 0) != 0)
        return 0;
    uintptr_t obj = load(path, why);
    if (!obj)
        return 0;
    if (!r_.derives_from(r_.class_of(obj), "MaterialInstance")) {
        *why = path + " is a " + r_.class_name(obj) + ", not a material instance";
        return 0;
    }
    int32_t oi = r_.index_of(obj);
    cached = {obj, oi, fingerprint(obj, oi)};
    return obj;
}

bool Looks::livery_copy(uintptr_t dynamic, uintptr_t season)
{
    if (!livery_copy_)
        livery_copy_ = r_.find_function(looks::LIVERY_DYNAMIC, looks::LIVERY_COPY);
    auto arg = livery_copy_ ? r_.find_property(livery_copy_, looks::LIVERY_COPY_ARG) : std::nullopt;
    uint32_t total = 0;
    if (!arg || arg->size != 8 || !p_.get(livery_copy_ + ue::STRUCT_PROPS_SIZE, &total) || total < 8 || total > 64)
        return false;
    std::vector<uint8_t> params(total, 0);
    std::memcpy(params.data() + arg->offset, &season, 8);
    return call(dynamic, livery_copy_, params);
}

bool Looks::livery_set(uintptr_t comp, size_t slot, uintptr_t season)
{
    if (!livery_set_)
        livery_set_ = r_.find_function(looks::LIVERY_PRIMITIVE, looks::LIVERY_SET);
    auto index = livery_set_ ? r_.find_property(livery_set_, looks::LIVERY_SET_INDEX) : std::nullopt;
    auto arg = livery_set_ ? r_.find_property(livery_set_, looks::LIVERY_SET_ARG) : std::nullopt;
    uint32_t total = 0;
    if (!index || index->size != 4 || !arg || arg->size != 8 || !p_.get(livery_set_ + ue::STRUCT_PROPS_SIZE, &total) ||
        total < 16 || total > 64)
        return false;
    std::vector<uint8_t> params(total, 0);
    int32_t at = int32_t(slot);
    std::memcpy(params.data() + index->offset, &at, 4);
    std::memcpy(params.data() + arg->offset, &season, 8);
    return call(comp, livery_set_, params);
}

size_t Looks::livery_car(uintptr_t actor, std::string *line)
{
    size_t copied = 0;
    uintptr_t cls = r_.class_of(actor);
    auto props = r_.object_properties(cls);
    for (const auto &prop : props) {
        uintptr_t ctl = 0;
        if (!p_.get(actor + prop.offset, &ctl) || !ctl)
            continue;
        int32_t ci = r_.index_of(ctl);
        uintptr_t ccls = r_.class_of(ctl);
        if (ci < 0 || r_.object(ci) != ctl || !ccls || dying(ctl, ci))
            continue;
        for (size_t w = 0; w < writes_.size(); w++) {
            if (!shapes_[w].redirect ||
                !(writes_[w].exact ? r_.object_name(ccls) == writes_[w].cls : r_.derives_from(ccls, writes_[w].cls)))
                continue;
            const looks::LiverySlot *ls = nullptr;
            for (const auto &x : looks::LIVERY_SLOTS)
                if (writes_[w].property == x.data)
                    ls = &x;
            auto slot_p = ls ? r_.find_property(ccls, ls->slot) : std::nullopt;
            uint32_t want[2] = {};
            if (!slot_p || slot_p->size != 8 || !p_.read(ctl + slot_p->offset, reinterpret_cast<uint8_t *>(want), sizeof want))
                continue;
            uint8_t team = 0xff;
            if (auto team_p = r_.find_property(ccls, looks::LIVERY_TEAM); team_p && team_p->size == 1)
                p_.get(ctl + team_p->offset, &team);
            if (!shapes_[w].entries.count(team))
                team = livery_car_team(actor, cls);
            std::string why;
            uintptr_t season = livery_held(ctl, ccls, ls->held);
            if (!season && shapes_[w].entries.count(team))
                season = livery_material(w, team, &why);
            if (!season) {
                if (!why.empty() && livery_missing_.insert(writes_[w].property + "/" + std::to_string(team)).second)
                    note("livery: " + r_.object_name(actor) + " team " + std::to_string(team) + " keeps its " + ls->slot +
                         " material: " + why);
                continue;
            }
            for (const auto &mp : props) {
                uintptr_t comp = 0;
                if (!p_.get(actor + mp.offset, &comp) || !comp)
                    continue;
                int32_t mi = r_.index_of(comp);
                uintptr_t mcls = r_.class_of(comp);
                if (mi < 0 || r_.object(mi) != comp || !mcls || dying(comp, mi) || !r_.derives_from(mcls, "MeshComponent"))
                    continue;
                auto slots = mesh_slots(comp, mcls);
                for (size_t k = 0; k < slots.size(); k++) {
                    const Slot &s = slots[k];
                    if (!s.named || !s.set ||
                        ((s.name[0] != want[0] || s.name[1] != want[1]) &&
                         (!ls->also || r_.name(s.name[0], s.name[1]) != ls->also)))
                        continue;
                    int32_t di = r_.index_of(s.set);
                    if (di < 0 || r_.object(di) != s.set || dying(s.set, di) || s.set == season)
                        continue;
                    if (!r_.derives_from(r_.class_of(s.set), looks::LIVERY_DYNAMIC)) {
                        if (!r_.derives_from(r_.class_of(s.set), "MaterialInstance") || !livery_set(comp, k, season))
                            continue;
                        copied++;
                        *line += "; " + r_.object_name(comp) + " slot " + std::to_string(k) + " " +
                                 r_.name(s.name[0], s.name[1]) + " " + r_.object_name(s.set) + " gives way to " +
                                 r_.object_name(season) + " (team " + std::to_string(team) + ")";
                        continue;
                    }
                    uint64_t print = fingerprint(s.set, di);
                    auto done = livery_done_.find(s.set);
                    if (done != livery_done_.end() && done->second == print)
                        continue;
                    auto parent_p = r_.find_property(r_.class_of(s.set), "Parent");
                    uintptr_t parent = 0;
                    if (parent_p && parent_p->size == 8)
                        p_.get(s.set + parent_p->offset, &parent);
                    if (parent != season && !livery_copy(s.set, season))
                        continue;
                    if (livery_done_.size() >= looks::LIVERY_DONE_MAX)
                        livery_done_.clear();
                    livery_done_[s.set] = print;
                    if (parent == season)
                        continue;
                    copied++;
                    *line += "; " + r_.object_name(comp) + " slot " + std::to_string(k) + " " + r_.name(s.name[0], s.name[1]) +
                             " " + r_.object_name(s.set) + " (from " +
                             (parent ? r_.object_name(parent) : std::string("nothing")) + ") takes " + r_.object_name(season) +
                             " (team " + std::to_string(team) + ")";
                }
            }
        }
    }
    return copied;
}

void Looks::livery_pass(int64_t now_ms)
{
    if (livery_watch_.empty())
        return;
    std::vector<LiveryWatch> watch, keep;
    watch.swap(livery_watch_);
    for (auto &w : watch) {
        if (r_.object(w.index) != w.actor || fingerprint(w.actor, w.index) != w.print || dying(w.actor, w.index))
            continue;
        keep.push_back(w);
        if (now_ms < w.due_ms)
            continue;
        keep.back().due_ms = now_ms + looks::LIVERY_CHECK_MS;
        parts_keep(w.actor);
        std::string line;
        size_t copied = livery_car(w.actor, &line);
        liveries_ += copied;
        if (copied && liveries_logged_ < looks::LIVERY_LOG_MAX) {
            liveries_logged_++;
            note("livery: " + r_.object_name(w.actor) + " (" + r_.class_name(w.actor) + ")" + line);
        }
    }
    for (const auto &w : livery_watch_)
        if (std::none_of(keep.begin(), keep.end(),
                         [&](const LiveryWatch &k) { return k.actor == w.actor && k.print == w.print; }))
            keep.push_back(w);
    livery_watch_ = std::move(keep);
}

bool Looks::parts_timer(uintptr_t function, uintptr_t actor, bool *active)
{
    auto object = r_.find_property(function, "Object");
    auto name = r_.find_property(function, "FunctionName");
    auto ret = active ? r_.find_property(function, "ReturnValue") : std::nullopt;
    uint32_t total = 0;
    if (!object || object->size != 8 || !name || name->size != 16 || (active && (!ret || ret->size != 1)) ||
        !p_.get(function + ue::STRUCT_PROPS_SIZE, &total) || total < 24 || total > 64)
        return false;
    std::u16string text(looks::PARTS_TOGGLE, looks::PARTS_TOGGLE + std::strlen(looks::PARTS_TOGGLE));
    text.push_back(u'\0');
    std::vector<uint8_t> params(total, 0);
    uint64_t data = reinterpret_cast<uintptr_t>(text.data());
    int32_t num = static_cast<int32_t>(text.size());
    std::memcpy(params.data() + object->offset, &actor, 8);
    std::memcpy(params.data() + name->offset, &data, 8);
    std::memcpy(params.data() + name->offset + 8, &num, 4);
    std::memcpy(params.data() + name->offset + 12, &num, 4);
    if (!call(parts_cdo_, function, params))
        return false;
    if (active)
        *active = params[ret->offset] != 0;
    return true;
}

int32_t Looks::parts_int(uintptr_t comp, uintptr_t function)
{
    auto ret = function ? r_.find_property(function, "ReturnValue") : std::nullopt;
    uint32_t total = 0;
    if (!comp || !ret || ret->size != 4 || !p_.get(function + ue::STRUCT_PROPS_SIZE, &total) || total < 4 || total > 16)
        return -1;
    std::vector<uint8_t> params(total, 0);
    int32_t value = -1;
    if (call(comp, function, params))
        std::memcpy(&value, params.data() + ret->offset, 4);
    return value;
}

void Looks::parts_keep(uintptr_t actor)
{
    uintptr_t cls = r_.class_of(actor);
    auto known = parts_classes_.find(cls);
    if (known == parts_classes_.end()) {
        std::string name = r_.object_name(cls);
        known =
            parts_classes_
                .emplace(cls, PartsClass{r_.find_function(name, looks::PARTS_TOGGLE), r_.find_function(name, looks::PARTS_SHOW)})
                .first;
    }
    if (!known->second.toggle || !known->second.show)
        return;
    if (!parts_cdo_) {
        parts_cdo_ = r_.find_object(looks::PARTS_TIMERS, looks::PARTS_TIMERS_CDO);
        parts_active_ = r_.find_function(looks::PARTS_TIMERS, looks::PARTS_ACTIVE);
        parts_clear_ = r_.find_function(looks::PARTS_TIMERS, looks::PARTS_CLEAR);
        parts_lods_ = r_.find_function(looks::PARTS_SKINNED, looks::PARTS_LODS);
        parts_lod_ = r_.find_function(looks::PARTS_SKINNED, looks::PARTS_LOD);
    }
    bool active = false;
    if (!parts_cdo_ || !parts_active_ || !parts_clear_ || !parts_timer(parts_active_, actor, &active) || !active ||
        !parts_timer(parts_clear_, actor, nullptr))
        return;
    std::vector<uint8_t> none(16, 0);
    call(actor, known->second.show, none);
    parts_++;
    if (parts_logged_ >= looks::PARTS_LOG_MAX)
        return;
    parts_logged_++;
    uintptr_t mesh = 0;
    if (auto mp = r_.find_property(cls, looks::PARTS_MESH); mp && mp->size == 8)
        p_.get(actor + mp->offset, &mesh);
    note("parts: " + r_.object_name(actor) + " (" + r_.class_name(actor) + ") keeps its wheels, steering wheel and driver; " +
         looks::PARTS_TOGGLE + " is off (" + looks::PARTS_MESH + " predicts LOD " + std::to_string(parts_int(mesh, parts_lod_)) +
         " of " + std::to_string(parts_int(mesh, parts_lods_)) + ")");
}

void Looks::log_slots(int64_t now_ms)
{
    if (slot_watch_.empty())
        return;
    std::vector<SlotWatch> keep;
    for (auto &w : slot_watch_) {
        if (!w.due_ms)
            w.due_ms = now_ms + looks::SLOT_DELAY_MS;
        if (now_ms < w.due_ms) {
            keep.push_back(w);
            continue;
        }
        if (slots_logged_ >= looks::SLOT_LOG_MAX || r_.object(w.index) != w.actor || r_.item_serial(w.index) != w.serial ||
            dying(w.actor, w.index))
            continue;
        slots_logged_++;
        std::string line = car_slots(w.actor);
        note("slots: " + r_.object_name(w.actor) + " (" + r_.class_name(w.actor) + ")" +
             (line.empty() ? std::string("; no mesh component read") : line));
    }
    slot_watch_ = std::move(keep);
}

void Looks::put_back_setup(std::string *drift)
{
    crash::Writing writing("car looks");
    size_t kept = 0;
    for (const auto &x : setup_writes_) {
        uintptr_t now = 0;
        if (r_.object(x.index) != x.object || fingerprint(x.object, x.index) != x.print || dying(x.object, x.index) ||
            !p_.get(x.address, &now) || now != x.look)
            continue;
        int32_t si = x.stock ? r_.index_of(x.stock) : -1;
        bool stock_ok = !x.stock || (si >= 0 && r_.object(si) == x.stock && !dying(x.stock, si) && x.write < shapes_.size() &&
                                     r_.is_subclass(r_.class_of(x.stock), shapes_[x.write].want_class));
        if (!stock_ok || !p_.write(x.address, &x.stock, 8))
            kept++;
    }
    if (kept)
        *drift += (drift->empty() ? "" : ", ") + std::to_string(kept) +
                  " car component(s) keep the look (their stock value is gone; the collector traces them)";
    setup_writes_.clear();
}

bool Looks::stock_bytes(const Target &t, uint8_t *out, std::map<std::string, uintptr_t> &reloaded, std::string *why)
{
    std::memcpy(out, t.stock, t.size);
    if (!t.stock_obj)
        return true;
    uintptr_t obj = t.stock_obj;
    if (!alive(obj, t.stock_index, t.stock_serial, t.stock_name, t.stock_class) || dying(obj, t.stock_index)) {
        auto it = reloaded.find(t.stock_path);
        if (it == reloaded.end()) {
            std::string load_why;
            uintptr_t again = load(t.stock_path, &load_why, false);
            if (!again || r_.object_name(again) != t.stock_name || r_.class_name(again) != t.stock_class) {
                *why = "the stock " + t.stock_class + " " + t.stock_path + " is gone and could not be loaded again (" + load_why +
                       ")";
                return false;
            }
            it = reloaded.emplace(t.stock_path, again).first;
        }
        obj = it->second;
    }
    std::memcpy(out, &obj, 8);
    return true;
}

size_t Looks::sweep(bool fix)
{
    crash::Writing writing("car looks");
    size_t strays = 0;
    std::set<uintptr_t> known;
    for (const auto &t : targets_)
        known.insert(t.address);
    std::map<std::string, uintptr_t> reloaded;
    int32_t n = r_.count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = r_.object(i);
        uintptr_t cls = r_.class_of(obj);
        if (!obj || !cls || !(r_.object_flags(obj) & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE)))
            continue;
        for (size_t w = 0; w < writes_.size(); w++) {
            if ((w < shapes_.size() && shapes_[w].redirect) || !writes_[w].object.empty())
                continue;
            if (!(writes_[w].exact ? r_.object_name(cls) == writes_[w].cls : r_.derives_from(cls, writes_[w].cls)))
                continue;
            const Target *like = nullptr;
            for (const auto &t : targets_)
                if (t.write == w && !t.entry) {
                    like = &t;
                    break;
                }
            auto prop = r_.find_property(cls, writes_[w].property);
            if (!like || !prop)
                continue;
            uintptr_t at = obj + prop->offset;
            uint8_t now[looks::TARGET_MAX] = {};
            if (known.count(at) || !p_.read(at, now, like->size) || std::memcmp(now, like->look, like->size) != 0)
                continue;
            strays++;
            std::string why;
            uint8_t back[looks::TARGET_MAX];
            if (fix && !(like->stock_obj && gc_blind(i)) && stock_bytes(*like, back, reloaded, &why))
                p_.write(at, back, like->size);
        }
    }
    return strays;
}

void Looks::put_back(std::string *drift, std::vector<std::string> *failed)
{
    crash::Writing writing("car looks");
    relay_on_ = setup_on_ = false;
    put_back_setup(drift);
    strays_ = sweep(true);
    std::map<std::string, uintptr_t> reloaded;
    std::map<uintptr_t, std::vector<MapEntry>> maps;
    std::map<uintptr_t, std::set<std::pair<uintptr_t, uint32_t>>> walks;
    std::vector<Target> kept;
    size_t nested_gone = 0, nested_other = 0;
    for (auto &t : targets_) {
        uint8_t now[looks::TARGET_MAX] = {};
        bool read = r_.object(t.index) == t.object && r_.item_serial(t.index) == t.serial && r_.class_name(t.object) == t.cls &&
                    (!t.entry || entry_live(t, &maps)) && (!t.nested || nested_live(t, &walks)) &&
                    p_.read(t.address, now, t.size);
        if (t.nested && !read) {
            nested_gone++;
            continue;
        }
        if (t.nested && !same(t, now, t.look)) {
            nested_other += !same(t, now, t.stock);
            continue;
        }
        if (!read) {
            *drift += (drift->empty() ? "" : ", ") + t.cls + " is gone";
            continue;
        }
        if (!same(t, now, t.look) && !same(t, now, t.stock))
            *drift += (drift->empty() ? "" : ", ") + t.cls + " held another value";
        uint8_t back[looks::TARGET_MAX];
        std::string why;
        if (!stock_bytes(t, back, reloaded, &why)) {
            failed->push_back(why);
            kept.push_back(t);
            continue;
        }
        p_.write(t.address, back, t.size);
        uint8_t check[looks::TARGET_MAX] = {};
        if (!p_.read(t.address, check, t.size) || std::memcmp(check, back, t.size) != 0) {
            failed->push_back(t.cls + " did not read back its stock value");
            kept.push_back(t);
        }
    }
    if (nested_gone)
        *drift += (drift->empty() ? "" : ", ") + std::to_string(nested_gone) + " soft path(s) are gone";
    if (nested_other)
        *drift += (drift->empty() ? "" : ", ") + std::to_string(nested_other) +
                  " soft path(s) held another value and are left as they are";
    targets_ = std::move(kept);
    applied_ = !targets_.empty();
    if (!applied_) {
        writes_.clear();
        set_.clear();
    }
}

Status Looks::restore(std::string *result)
{
    bool was = applied_;
    follow_ = false;
    if (state_ == "applied")
        state_.clear();
    drop("cancelled by restore");
    std::string drift;
    std::vector<std::string> failed;
    put_back(&drift, &failed);
    swofty::json::Object o;
    o["was_applied"] = was;
    o["stock"] = failed.empty();
    o["drift"] = drift;
    o["strays_fixed"] = static_cast<int64_t>(strays_);
    swofty::json::Array f;
    for (const auto &x : failed)
        f.push_back(swofty::json::Value(x));
    o["failed"] = swofty::json::Value(std::move(f));
    *result = swofty::json::dump(swofty::json::Value(std::move(o)));
    if (failed.empty())
        trust();
    if (!failed.empty())
        return Status::failed("not every stock value could be put back (" + failed.front() + "); the season value stays on " +
                              std::to_string(failed.size()) + " target(s)");
    return Status::good();
}

Status Looks::probe(std::string_view json, std::string *result) const
{
    swofty::json::Error err;
    const swofty::json::Value in = swofty::json::parse(json, &err);
    const auto *list = in["writes"].if_array();
    if (!in.is_object() || !list || list->empty() || list->size() > looks::MAX_WRITES)
        return Status::refused("probe takes {\"writes\": [{\"class\", \"property\", \"exact\"?}, ...]}");
    const auto first_gc = r_.first_gc_index();
    swofty::json::Array out;
    for (const auto &w : *list) {
        std::string cls(w["class"].as_string()), property(w["property"].as_string());
        bool exact = w["exact"].as_bool();
        if (!name_ok(cls) || !name_ok(property))
            return Status::refused("a probe entry needs plain class and property names");
        swofty::json::Object e;
        e["class"] = cls;
        e["property"] = property;
        auto classes = r_.find_classes(cls);
        e["classes"] = static_cast<int64_t>(classes.size());
        std::optional<Property> found;
        if (!classes.empty() && (found = r_.find_property(classes[0], property))) {
            e["type"] = found->type;
            e["size"] = static_cast<int64_t>(found->size);
            e["offset"] = static_cast<int64_t>(found->offset);
            if (found->inner)
                e["inner"] = r_.object_name(found->inner);
        }
        swofty::json::Array objs;
        std::map<int, int64_t> bits;
        int64_t cdo = 0, archetype = 0, instances = 0;
        int32_t n = r_.count();
        for (int32_t i = 0; i < n; i++) {
            uintptr_t obj = r_.object(i);
            uintptr_t c = r_.class_of(obj);
            if (!obj || !c || !(exact ? r_.object_name(c) == cls : r_.derives_from(c, cls)))
                continue;
            uint32_t flags = r_.object_flags(obj), item = r_.item_flags(i);
            (flags & ue::RF_CLASS_DEFAULT ? cdo : flags & ue::RF_ARCHETYPE ? archetype : instances)++;
            for (int b = 0; b < 32; b++)
                if (item & (1u << b))
                    bits[b]++;
            if (objs.size() < 32) {
                swofty::json::Object o;
                o["name"] = r_.object_name(obj);
                o["class"] = r_.class_name(obj);
                o["flags"] = static_cast<int64_t>(flags);
                o["item_flags"] = static_cast<int64_t>(item);
                o["serial"] = static_cast<int64_t>(r_.item_serial(i));
                o["index"] = static_cast<int64_t>(i);
                o["cluster"] = static_cast<int64_t>(r_.item_cluster(i));
                o["gc_traced"] = first_gc && i >= *first_gc;
                if (found) {
                    uint8_t v[looks::TARGET_MAX] = {};
                    if (found->type == "ObjectProperty" && p_.read(obj + found->offset, v, 8)) {
                        uintptr_t value = 0;
                        std::memcpy(&value, v, 8);
                        o["value"] = value ? r_.class_name(value) + " " + path_name(r_, value) : std::string("(empty)");
                        if (value) {
                            int32_t vi = r_.index_of(value);
                            o["value_index"] = static_cast<int64_t>(vi);
                            o["value_item_flags"] = static_cast<int64_t>(r_.item_flags(vi));
                            o["value_cluster"] = static_cast<int64_t>(r_.item_cluster(vi));
                        }
                    } else if (found->type == "StructProperty" && found->size == looks::PATH_SIZE &&
                               p_.read(obj + found->offset, v, 16)) {
                        o["value"] = soft_text(r_, v);
                    } else if (found->type == "SoftObjectProperty" && p_.read(obj + found->offset, v, 24)) {
                        o["value"] = soft_text(r_, v + looks::SOFT_PTR_PATH);
                    }
                }
                objs.push_back(swofty::json::Value(std::move(o)));
            }
        }
        swofty::json::Object hist;
        for (const auto &[b, count] : bits)
            hist[std::to_string(b)] = count;
        e["cdo"] = cdo;
        e["archetype"] = archetype;
        e["instances"] = instances;
        e["item_bits"] = swofty::json::Value(std::move(hist));
        e["objects"] = swofty::json::Value(std::move(objs));
        out.push_back(swofty::json::Value(std::move(e)));
    }
    swofty::json::Object o;
    o["first_gc_index"] = first_gc ? static_cast<int64_t>(*first_gc) : int64_t(-1);
    o["probe"] = swofty::json::Value(std::move(out));
    *result = swofty::json::dump(swofty::json::Value(std::move(o)));
    return Status::good();
}

std::string Looks::status_json()
{
    swofty::json::Object o;
    o["applied"] = applied_;
    o["set"] = set_;
    o["gate"] = applied_ ? (gate_cars_ ? looks::GATE_CARS : "all") : "";
    o["state"] = pending_ ? std::string("pending") : state_.empty() ? std::string("none") : state_;
    o["pending"] = pending_;
    if (pending_) {
        o["pending_set"] = pending_set_;
        o["min_alive"] = static_cast<int64_t>(min_alive_);
    }
    o["reason"] = reason_;
    o["follow"] = applied_ && follow_;
    if (applied_ && follow_) {
        o["follow_added"] = static_cast<int64_t>(follow_added_);
        o["follow_rewritten"] = static_cast<int64_t>(follow_rewritten_);
        o["follow_skipped"] = static_cast<int64_t>(follow_skipped_);
        o["follow_unfinished"] = static_cast<int64_t>(follow_unfinished_);
        o["follow_waiting"] = static_cast<int64_t>(follow_waiting_);
    }
    o["relay"] = relay_on_ ? relay_asset_ : std::string();
    o["relay_loads"] = static_cast<int64_t>(relay_loads_);
    o["relay_fallbacks"] = static_cast<int64_t>(relay_fallbacks_);
    o["relay_calls"] = static_cast<int64_t>(relay_calls_);
    o["relay_skips"] = static_cast<int64_t>(relay_skips_);
    o["setup"] = setup_on_;
    o["setup_cars"] = static_cast<int64_t>(setups_);
    o["setup_written"] = static_cast<int64_t>(setup_written_);
    swofty::json::Array arr;
    for (size_t w = 0; w < writes_.size(); w++) {
        int64_t count = 0;
        bool stock = true;
        for (const auto &t : targets_) {
            if (t.write != w)
                continue;
            count++;
            uint8_t now[looks::TARGET_MAX] = {};
            if (!p_.read(t.address, now, t.size) || !same(t, now, t.stock))
                stock = false;
        }
        swofty::json::Object e;
        if (writes_[w].object.empty()) {
            e["class"] = writes_[w].cls;
            e["property"] = writes_[w].property;
        } else {
            e["object"] = writes_[w].object;
        }
        e["targets"] = count;
        e["stock"] = stock;
        arr.push_back(swofty::json::Value(std::move(e)));
    }
    o["writes"] = swofty::json::Value(std::move(arr));
    int64_t strays = static_cast<int64_t>(sweep(false));
    o["strays"] = strays;
    o["stock"] = !applied_ && strays == 0;
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

} // namespace f1m
