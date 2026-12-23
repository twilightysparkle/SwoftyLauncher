#include "race_rules.hpp"
#include "crash.hpp"

#include <cstring>
#include <functional>

namespace f1m {

namespace {

constexpr const char *TRACK_COMPONENT = "RaceSimTrackComponent", *CONTROL_ASSET = "RaceSimRaceControlDataAsset",
                     *SIM_ASSET = "RaceSimDataAsset";

bool is_default(const Reflection &r, uintptr_t obj) { return r.object_name(obj).rfind("Default__", 0) == 0; }

} // namespace

void RaceRules::say(const std::string &line) const
{
    if (log_)
        log_(line);
}

RaceRules::Owner RaceRules::owner_of(int32_t index, uintptr_t obj) const
{
    Owner o;
    o.obj = obj;
    o.index = index;
    o.cls = r_.class_of(obj);
    o.outer = r_.outer_of(obj);
    o.serial = r_.item_serial(index);
    p_.get(obj + ue::OBJ_NAME, &o.name);
    return o;
}

// A slot's serial number is 0 until something takes a weak pointer to the object, so a 0 saved matches any later one.
bool RaceRules::alive(const Owner &o) const
{
    if (r_.object(o.index) != o.obj ||
        (r_.item_flags(o.index) & (ue::ITEM_GARBAGE | ue::ITEM_UNREACHABLE | ue::ITEM_PENDING_KILL)))
        return false;
    Owner now = owner_of(o.index, o.obj);
    return now.cls == o.cls && now.outer == o.outer && now.name == o.name && (!o.serial || now.serial == o.serial);
}

void RaceRules::forget_dead(uintptr_t at)
{
    auto it = saved_.find(at);
    if (it != saved_.end() && !alive(it->second.owner))
        saved_.erase(it);
}

void RaceRules::note(Saved s)
{
    auto it = saved_.find(s.at);
    if (it == saved_.end())
        saved_.emplace(s.at, s);
    else
        it->second.wrote = s.wrote;
}

void RaceRules::write_float(const Owner &o, std::string_view prop, float value)
{
    crash::Writing writing("race rules");
    auto pr = r_.find_property(o.cls, prop);
    if (!pr || pr->size != sizeof(float))
        return;
    float now = 0;
    uintptr_t at = o.obj + pr->offset;
    forget_dead(at);
    if (!p_.get(at, &now))
        return;
    uint32_t wrote = 0;
    std::memcpy(&wrote, &value, sizeof wrote);
    Saved s;
    s.owner = o;
    s.at = at;
    s.size = sizeof(float);
    std::memcpy(&s.stock, &now, sizeof now);
    s.wrote = wrote;
    if (now == value && !saved_.count(at))
        return;
    if (now != value && !p_.put(at, value))
        return;
    if (!saved_.count(at))
        say("race.rules: " + std::string(prop) + " of " + r_.object_name(o.obj) + " " + std::to_string(now) + " -> " +
            std::to_string(value));
    note(s);
}

void RaceRules::write_array_empty(const Owner &o, std::string_view prop)
{
    crash::Writing writing("race rules");
    auto pr = r_.find_property(o.cls, prop);
    if (!pr)
        return;
    uintptr_t at = o.obj + pr->offset + ue::TARRAY_NUM;
    forget_dead(at);
    int32_t num = 0;
    if (!p_.get(at, &num))
        return;
    if (num == 0 && !saved_.count(at))
        return;
    Saved s;
    s.owner = o;
    s.at = at;
    s.size = sizeof(int32_t);
    s.stock = static_cast<uint32_t>(num);
    s.wrote = 0;
    if (num != 0 && !p_.put(at, int32_t{0}))
        return;
    if (!saved_.count(at))
        say("race.rules: " + std::string(prop) + " of " + r_.object_name(o.obj) + " " + std::to_string(num) + " -> 0");
    note(s);
}

bool RaceRules::find_classes()
{
    uintptr_t found[3] = {};
    const char *names[3] = {TRACK_COMPONENT, CONTROL_ASSET, SIM_ASSET};
    int32_t n = r_.count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = r_.object(i);
        if (!obj || r_.class_of(obj) != r_.class_of(r_.class_of(obj)))
            continue;
        std::string nm = r_.object_name(obj);
        for (int k = 0; k < 3; k++)
            if (!found[k] && nm == names[k])
                found[k] = obj;
    }
    if (!found[0] || !found[1] || !found[2])
        return false;
    classes_.assign(found, found + 3);
    classes_ready_ = true;
    return true;
}

void RaceRules::scan()
{
    if (!classes_ready_ && !find_classes())
        return;
    int drs = 0, ers = 0;
    int32_t n = r_.count();
    for (int32_t i = 0; i < n; i++) {
        uintptr_t obj = r_.object(i);
        if (!obj)
            continue;
        uintptr_t c = r_.class_of(obj);
        if (c != classes_[0] && c != classes_[1] && c != classes_[2])
            continue;
        if (r_.item_flags(i) & (ue::ITEM_GARBAGE | ue::ITEM_UNREACHABLE | ue::ITEM_PENDING_KILL))
            continue;
        if (drs_off_ && c == classes_[0] && !is_default(r_, obj)) {
            write_array_empty(owner_of(i, obj), "m_DRSZoneStart");
            write_array_empty(owner_of(i, obj), "m_DRSZoneEnd");
            write_array_empty(owner_of(i, obj), "m_DRSDetection");
            drs++;
        } else if (drs_off_ && c == classes_[1]) {
            write_float(owner_of(i, obj), "MaxWaterOnTrackForDRS_MM", race_rules::WATER_LIMIT_OFF);
            drs++;
        } else if (ers_off_ && c == classes_[2]) {
            auto inactive = r_.find_property(c, "ERSAccelerationMultiplier_Inactive");
            float neutral = 0;
            if (inactive && p_.get(obj + inactive->offset, &neutral)) {
                write_float(owner_of(i, obj), "ERSAccelerationMultiplier_Active", neutral);
                write_float(owner_of(i, obj), "ERSAccelDeployBatteryRate", 0.0f);
                write_float(owner_of(i, obj), "ERSBrakingChargeBatteryRate", 0.0f);
                ers++;
            }
        }
    }
    drs_targets_ = drs;
    ers_targets_ = ers;
}

void RaceRules::tick(uint64_t now_ms)
{
    if (!active() || now_ms - last_scan_ms_ < race_rules::SCAN_MS)
        return;
    last_scan_ms_ = now_ms;
    scan();
}

Status RaceRules::set(std::string_view json, std::string *result)
{
    swofty::json::Error err;
    const swofty::json::Value in = swofty::json::parse(json, &err);
    if (!in.is_object())
        return Status::refused("race.rules.set takes {\"drs\": bool?, \"ers\": bool?}");
    bool drs = in["drs"].is_null() || in["drs"].as_bool(true);
    bool ers = in["ers"].is_null() || in["ers"].as_bool(true);
    std::vector<std::string> failed;
    put_back(&failed);
    if (!failed.empty())
        return Status::failed("the rules applied before could not be put back (" + failed.front() + ")");
    drs_off_ = !drs;
    ers_off_ = !ers;
    last_scan_ms_ = 0;
    if (active())
        scan();
    say(std::string("race.rules: drs ") + (drs ? "stock" : "off") + ", ers " + (ers ? "stock" : "off") + ", targets " +
        std::to_string(drs_targets_) + "/" + std::to_string(ers_targets_));
    if (result)
        *result = status_json();
    return Status::good();
}

void RaceRules::put_back(std::vector<std::string> *failed)
{
    crash::Writing writing("race rules");
    for (auto &[at, s] : saved_) {
        uint64_t now = 0;
        if (!alive(s.owner) || !p_.read(at, &now, s.size)) {
            continue;
        }
        if (std::memcmp(&now, &s.wrote, s.size) != 0)
            continue;
        if (!p_.write(at, &s.stock, s.size))
            failed->push_back("write");
    }
    if (failed->empty())
        saved_.clear();
}

Status RaceRules::restore(std::string *result)
{
    std::vector<std::string> failed;
    put_back(&failed);
    drs_off_ = ers_off_ = false;
    drs_targets_ = ers_targets_ = 0;
    if (result)
        *result = status_json();
    if (!failed.empty())
        return Status::failed("a value could not be put back (" + failed.front() + ")");
    return Status::good();
}

Status RaceRules::probe(std::string_view json, std::string *result)
{
    swofty::json::Error err;
    const swofty::json::Value in = swofty::json::parse(json, &err);
    std::string cls(in["class"].as_string());
    std::string prop(in["property"].as_string());
    if (cls.empty() || prop.empty())
        return Status::refused("race.rules.probe takes {\"class\": name, \"property\": name}");
    swofty::json::Array rows;
    int32_t n = r_.count();
    for (int32_t i = 0; i < n && rows.size() < 64; i++) {
        uintptr_t obj = r_.object(i);
        if (!obj || r_.class_name(obj) != cls)
            continue;
        uintptr_t c = r_.class_of(obj);
        auto pr = c ? r_.find_property(c, prop) : std::nullopt;
        if (!pr)
            continue;
        swofty::json::Object row;
        row["name"] = r_.object_name(obj);
        row["flags"] = static_cast<int64_t>(r_.object_flags(obj));
        if (pr->size == sizeof(float)) {
            float v = 0;
            if (p_.get(obj + pr->offset, &v))
                row["float"] = static_cast<double>(v);
        } else if (pr->size == 16) {
            int32_t num = -1;
            if (p_.get(obj + pr->offset + ue::TARRAY_NUM, &num))
                row["num"] = static_cast<int64_t>(num);
        } else if (pr->size == 1) {
            uint8_t v = 0;
            if (p_.get(obj + pr->offset, &v))
                row["byte"] = static_cast<int64_t>(v);
        } else if (pr->size == 4) {
            int32_t v = 0;
            if (p_.get(obj + pr->offset, &v))
                row["int"] = static_cast<int64_t>(v);
        }
        rows.push_back(swofty::json::Value(std::move(row)));
    }
    if (result) {
        swofty::json::Object o;
        o["objects"] = swofty::json::Value(std::move(rows));
        *result = swofty::json::dump(swofty::json::Value(std::move(o)));
    }
    return Status::good();
}

std::string RaceRules::status_json() const
{
    swofty::json::Object o;
    o["drs_off"] = drs_off_;
    o["ers_off"] = ers_off_;
    o["drs_targets"] = static_cast<int64_t>(drs_targets_);
    o["ers_targets"] = static_cast<int64_t>(ers_targets_);
    o["written"] = static_cast<int64_t>(saved_.size());
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

} // namespace f1m
