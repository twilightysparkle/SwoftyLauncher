#include "looks.hpp"

#include <algorithm>
#include <cctype>
#include <cstring>
#include <set>

#include <swofty/json.hpp>

namespace f1m {

namespace {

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
    if (!call(load_cdo_, load_, params)) {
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

Status Looks::apply(std::string_view json, std::string *result)
{
    swofty::json::Error err;
    const swofty::json::Value in = swofty::json::parse(json, &err);
    const auto *list = in["writes"].if_array();
    if (!in.is_object() || !list || list->empty() || list->size() > looks::MAX_WRITES || !in["set"].is_string())
        return Status::refused(
            "a look set is {\"set\": \"<id>\", \"writes\": [{\"class\", \"property\", \"asset\"}, ...]} with 1 to " +
            std::to_string(looks::MAX_WRITES) + " writes");
    std::vector<Write> writes;
    for (const auto &w : *list) {
        Write x{std::string(w["class"].as_string()), std::string(w["property"].as_string()), std::string(w["asset"].as_string()),
                std::string(w["class_asset"].as_string()), w["exact"].as_bool()};
        std::string package, asset;
        if (!name_ok(x.cls) || !name_ok(x.property) || !path_ok(x.asset) || !split_path(x.asset, &package, &asset) ||
            (!x.class_asset.empty() && !path_ok(x.class_asset, "/Game/")))
            return Status::refused("a write is {\"class\": \"<name>\", \"property\": \"<name>\", \"asset\": \"" +
                                   std::string(looks::ASSET_ROOT) + "<year>/...\"}: " + x.cls + "." + x.property);
        writes.push_back(std::move(x));
    }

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

    std::vector<uintptr_t> loaded(writes.size(), 0);
    std::string why;
    for (size_t i = 0; i < writes.size(); i++) {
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
            if (writes[i].exact ? r_.object_name(cls) == writes[i].cls : r_.derives_from(cls, writes[i].cls))
                m |= uint64_t(1) << i;
        return mask[cls] = m;
    };
    std::vector<Target> targets;
    std::set<std::string> alive_names;
    int32_t n = r_.count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = r_.object(i);
        uintptr_t cls = r_.class_of(obj);
        if (!obj || !cls)
            continue;
        uint64_t m = classmask(cls);
        if (!m)
            continue;
        if (!(r_.object_flags(obj) & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE))) {
            alive_names.insert(r_.object_name(obj) + " (" + r_.class_name(obj) + ")");
            continue;
        }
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
    if (!alive_names.empty()) {
        std::string names;
        int shown = 0;
        for (const auto &a : alive_names)
            if (shown++ < 4)
                names += (names.empty() ? "" : ", ") + a;
        return Status::busy("a car or its parts is alive (" + std::to_string(alive_names.size()) + "): " + names);
    }
    for (size_t w = 0; w < writes.size(); w++)
        if (std::none_of(targets.begin(), targets.end(), [&](const Target &t) { return t.write == w; }))
            return Status::failed(writes[w].cls + " has no class default object in memory");

    swofty::json::Array stock_log;
    for (auto &t : targets) {
        if (!p_.read(t.address, t.stock, t.size))
            return Status::failed(t.cls + " does not read");
        const Write &w = writes[t.write];
        if (plans[t.write].hard) {
            uintptr_t stock_obj = 0;
            std::memcpy(&stock_obj, t.stock, 8);
            uintptr_t want = loaded[t.write], have = r_.class_of(want);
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
        } else {
            std::string package, asset;
            split_path(w.asset, &package, &asset);
            uint64_t pkg = 0, name = 0;
            if (!fname(package, &pkg) || !fname(asset, &name))
                return Status::failed("Conv_StringToName did not answer for " + w.asset);
            uint8_t *names = t.look + (plans[t.write].soft_ptr ? looks::SOFT_PTR_PATH : 0);
            std::memcpy(names, &pkg, 8);
            std::memcpy(names + 8, &name, 8);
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
        for (size_t i = 0; i < done; i++)
            p_.write(targets[i].address, targets[i].stock, targets[i].size);
        return Status::failed("a write did not read back; the " + std::to_string(done) + " before it are put back");
    }
    applied_ = true;
    set_ = std::string(in["set"].as_string());
    writes_ = std::move(writes);
    targets_ = std::move(targets);
    swofty::json::Object o;
    o["set"] = set_;
    o["writes"] = static_cast<int64_t>(writes_.size());
    o["targets"] = static_cast<int64_t>(targets_.size());
    o["restored_previous"] = restored_previous;
    o["stock_log"] = swofty::json::Value(std::move(stock_log));
    *result = swofty::json::dump(swofty::json::Value(std::move(o)));
    return Status::good();
}

bool Looks::stock_bytes(const Target &t, uint8_t *out, std::map<std::string, uintptr_t> &reloaded, std::string *why)
{
    std::memcpy(out, t.stock, t.size);
    if (!t.stock_obj)
        return true;
    uintptr_t obj = t.stock_obj;
    if (!alive(obj, t.stock_index, t.stock_serial, t.stock_name, t.stock_class)) {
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
            if (!(writes_[w].exact ? r_.object_name(cls) == writes_[w].cls : r_.derives_from(cls, writes_[w].cls)))
                continue;
            const Target *like = nullptr;
            for (const auto &t : targets_)
                if (t.write == w) {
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
            if (fix && stock_bytes(*like, back, reloaded, &why))
                p_.write(at, back, like->size);
        }
    }
    return strays;
}

void Looks::put_back(std::string *drift, std::vector<std::string> *failed)
{
    strays_ = sweep(true);
    std::map<std::string, uintptr_t> reloaded;
    std::vector<Target> kept;
    for (auto &t : targets_) {
        uint8_t now[looks::TARGET_MAX] = {};
        bool read = r_.object(t.index) == t.object && r_.item_serial(t.index) == t.serial && r_.class_name(t.object) == t.cls &&
                    p_.read(t.address, now, t.size);
        if (!read) {
            *drift += (drift->empty() ? "" : ", ") + t.cls + " is gone";
            continue;
        }
        if (std::memcmp(now, t.look, t.size) != 0 && std::memcmp(now, t.stock, t.size) != 0)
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
                if (found) {
                    uint8_t v[looks::TARGET_MAX] = {};
                    if (found->type == "ObjectProperty" && p_.read(obj + found->offset, v, 8)) {
                        uintptr_t value = 0;
                        std::memcpy(&value, v, 8);
                        o["value"] = value ? r_.class_name(value) + " " + path_name(r_, value) : std::string("(empty)");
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
    o["probe"] = swofty::json::Value(std::move(out));
    *result = swofty::json::dump(swofty::json::Value(std::move(o)));
    return Status::good();
}

std::string Looks::status_json()
{
    swofty::json::Object o;
    o["applied"] = applied_;
    o["set"] = set_;
    swofty::json::Array arr;
    for (size_t w = 0; w < writes_.size(); w++) {
        int64_t count = 0;
        bool stock = true;
        for (const auto &t : targets_) {
            if (t.write != w)
                continue;
            count++;
            uint8_t now[looks::TARGET_MAX] = {};
            if (!p_.read(t.address, now, t.size) || std::memcmp(now, t.stock, t.size) != 0)
                stock = false;
        }
        swofty::json::Object e;
        e["class"] = writes_[w].cls;
        e["property"] = writes_[w].property;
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
