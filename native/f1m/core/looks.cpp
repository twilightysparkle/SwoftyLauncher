#include "looks.hpp"

#include <algorithm>
#include <cctype>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <set>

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
        Write x{std::string(w["class"].as_string()), std::string(w["property"].as_string()), std::string(w["asset"].as_string()),
                std::string(w["class_asset"].as_string()), w["exact"].as_bool()};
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
        std::string key = w.cls + "." + w.property;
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
                k.match = k.match || (w.exact ? k.name == w.cls : r_.derives_from(cls, w.cls));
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
            if (!(w.exact ? r_.object_name(cls) == w.cls : r_.derives_from(cls, w.cls)))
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
    return false;
}

void Looks::note(const std::string &line) const
{
    if (log_)
        log_("career.looks pending: " + line);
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
            std::string why;
            int32_t wi = r_.index_of(want);
            note("hard pointer " + r_.object_name(t.object) + " (" + t.cls + ") " + w.property + " at 0x" + hex(t.address) +
                 " (holder index " + std::to_string(t.index) + ", item flags 0x" + hex(r_.item_flags(t.index)) + ", cluster " +
                 std::to_string(r_.item_cluster(t.index)) + ") <- " + r_.object_name(want) + " (" + r_.class_name(want) +
                 ", index " + std::to_string(wi) + ", flags 0x" + hex(r_.object_flags(want)) + ", item flags 0x" +
                 hex(r_.item_flags(wi)) + ", cluster " + std::to_string(r_.item_cluster(wi)) + "), stock " +
                 (stock_obj ? r_.object_name(stock_obj) : std::string("(empty)")));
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

    for (const auto &t : targets)
        if (!(r_.object_flags(t.object) & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE)) || t.object != r_.object(t.index))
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
        for (size_t i = 0; i <= done && i < targets.size(); i++)
            p_.write(targets[i].address, targets[i].stock, targets[i].size);
        return Status::failed("a write did not read back; the " + std::to_string(done) + " before it and it are put back");
    }
    applied_ = true;
    state_ = "applied";
    reason_.clear();
    set_ = std::string(in["set"].as_string());
    writes_ = std::move(writes);
    targets_ = std::move(targets);
    gate_cars_ = gate_cars;
    follow_ = follow;
    live_hard_ = in["live_hard"].as_bool();
    career_seen_ = career_ && career_();
    career_null_ms_ = last_follow_census_ms_ = 0;
    follow_unfinished_ = follow_waiting_ = 0;
    seen_.clear();
    follow_added_ = follow_rewritten_ = follow_skipped_ = follow_logged_ = follow_last_logged_ = 0;
    last_follow_ms_ = last_follow_log_ms_ = 0;
    follow_ms_ = looks::FOLLOW_MS;
    shapes_.assign(writes_.size(), Shape{});
    for (size_t w = 0; w < writes_.size(); w++) {
        Shape &s = shapes_[w];
        s.hard = plans[w].hard;
        s.soft_ptr = plans[w].soft_ptr;
        for (const auto &t : targets_)
            if (t.write == w) {
                s.size = t.size;
                std::memcpy(s.look, t.look, sizeof s.look);
                break;
            }
        if (s.hard) {
            s.loaded = loaded[w];
            s.loaded_index = r_.index_of(s.loaded);
            s.loaded_serial = r_.item_serial(s.loaded_index);
            s.loaded_name = r_.object_name(s.loaded);
            s.loaded_class = r_.class_name(s.loaded);
        }
    }
    Census after = census(writes_, gate_cars);
    std::string readback = cutscene_readback(after, writes_);
    note("census after write: " + census_text(after));
    note("cutscene car read-back: " + (readback.empty() ? std::string("(no live CutsceneCar_C)") : readback));
    swofty::json::Object o;
    o["set"] = set_;
    o["gate"] = gate_cars ? looks::GATE_CARS : "all";
    o["follow"] = follow;
    o["cutscene_readback"] = readback;
    o["writes"] = static_cast<int64_t>(writes_.size());
    o["targets"] = static_cast<int64_t>(targets_.size());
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
    if (alive(s.loaded, s.loaded_index, s.loaded_serial, s.loaded_name, s.loaded_class))
        return true;
    std::string why;
    uintptr_t again = load(writes_[w].asset, &why);
    if (!again) {
        note("follow: " + writes_[w].asset + " is not loadable (" + why + ")");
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

void Looks::follow_pass(int64_t now_ms)
{
    if (last_follow_ms_ && now_ms - last_follow_ms_ < follow_ms_)
        return;
    last_follow_ms_ = now_ms;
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
    std::vector<bool> ready(writes_.size(), false);
    for (size_t w = 0; w < writes_.size(); w++)
        ready[w] = follow_ready(w);

    std::map<uintptr_t, size_t> known;
    for (size_t i = 0; i < targets_.size(); i++)
        known[targets_[i].address] = i;
    std::vector<const Target *> like(writes_.size(), nullptr);
    for (const auto &t : targets_)
        if (!like[t.write])
            like[t.write] = &t;

    struct Match {
        uint64_t mask = 0;
        bool exempt = false;
        std::map<size_t, Property> props;
    };
    std::map<uintptr_t, Match> classes;
    std::vector<Target> added;
    std::map<uintptr_t, int32_t> seen_now;
    size_t live_new = 0, rewrote = 0, skipped = 0, unfinished_n = 0, waiting_n = 0;
    std::string sample;
    int32_t n = r_.count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = r_.object(i);
        uintptr_t cls = r_.class_of(obj);
        if (!obj || !cls)
            continue;
        auto it = classes.find(cls);
        if (it == classes.end()) {
            Match m;
            std::string name = r_.object_name(cls);
            for (size_t w = 0; w < writes_.size(); w++)
                if (writes_[w].exact ? name == writes_[w].cls : r_.derives_from(cls, writes_[w].cls)) {
                    auto prop = r_.find_property(cls, writes_[w].property);
                    auto first = like[w] ? r_.find_property(r_.class_of(like[w]->object), writes_[w].property) : std::nullopt;
                    if (prop && first && prop->offset == first->offset && prop->size == first->size) {
                        m.mask |= uint64_t(1) << w;
                        m.props.emplace(w, *prop);
                    }
                }
            m.exempt = gate_cars_ && name == looks::CAR_EXEMPT;
            it = classes.emplace(cls, std::move(m)).first;
        }
        const Match &m = it->second;
        if (!m.mask)
            continue;
        uint32_t flags = r_.object_flags(obj);
        bool def = flags & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE);
        if (dying(obj, i) || (!def && m.exempt))
            continue;
        if (unfinished(obj)) {
            unfinished_n++;
            continue;
        }
        if (!def) {
            int32_t serial = r_.item_serial(i);
            seen_now[obj] = serial;
            auto before = seen_.find(obj);
            if (before == seen_.end() || before->second != serial) {
                waiting_n++;
                continue;
            }
        }
        for (size_t w = 0; w < writes_.size(); w++) {
            if (!(m.mask & (uint64_t(1) << w)) || !ready[w] || !like[w])
                continue;
            const Shape &s = shapes_[w];
            if (!def && s.hard && !live_hard_)
                continue;
            const Property &prop = m.props.at(w);
            uintptr_t at = obj + prop.offset;
            uint8_t now[looks::TARGET_MAX] = {};
            if (!p_.read(at, now, s.size))
                continue;
            bool have = std::memcmp(now, s.look, s.size) == 0;
            auto k = known.find(at);
            if (k != known.end()) {
                Target &t = targets_[k->second];
                if (t.object == obj && t.serial == r_.item_serial(i)) {
                    if (have)
                        continue;
                    if (p_.write(at, s.look, s.size)) {
                        rewrote++;
                        follow_rewritten_++;
                    }
                    continue;
                }
                targets_[k->second].address = 0;
            }
            Target t = *like[w];
            for (const auto &o : targets_)
                if (o.write == w && o.cls == r_.class_name(obj)) {
                    t = o;
                    break;
                }
            t.object = obj;
            t.address = at;
            t.index = i;
            t.serial = r_.item_serial(i);
            t.cls = r_.class_name(obj);
            t.write = w;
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
    }
    seen_ = std::move(seen_now);
    for (auto &t : added)
        targets_.push_back(std::move(t));
    targets_.erase(std::remove_if(targets_.begin(), targets_.end(),
                                  [&](const Target &t) {
                                      return !t.address ||
                                             (r_.object(t.index) != t.object || r_.item_serial(t.index) != t.serial);
                                  }),
                   targets_.end());
    follow_added_ += added.size();
    follow_unfinished_ = unfinished_n;
    follow_waiting_ = waiting_n;
    if (!last_follow_census_ms_ || now_ms - last_follow_census_ms_ >= looks::FOLLOW_LOG_MS) {
        last_follow_census_ms_ = now_ms;
        note("follow: census: " + std::to_string(targets_.size()) + " targets, " + std::to_string(unfinished_n) +
             " objects not finished (flags), " + std::to_string(waiting_n) + " waiting for a second sighting, skipped " +
             std::to_string(follow_skipped_) + ", pass " + std::to_string(last_follow_us_) + " us");
    }
    last_follow_us_ = std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now() - began).count();
    follow_ms_ = last_follow_us_ > looks::SLOW_PASS_US ? looks::FOLLOW_SLOW_MS : looks::FOLLOW_MS;
    if (!sample.empty() || rewrote) {
        note("follow: wrote " + std::to_string(added.size()) + " new target(s) (" + std::to_string(live_new) + " live), wrote " +
             std::to_string(rewrote) + " again, skipped " + std::to_string(skipped) + ", " + std::to_string(targets_.size()) +
             " targets, pass " + std::to_string(last_follow_us_) + " us: " + sample);
    }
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
                o["index"] = static_cast<int64_t>(i);
                o["cluster"] = static_cast<int64_t>(r_.item_cluster(i));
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
