#include "looks_guard.hpp"

#include <algorithm>
#include <fstream>
#include <system_error>

#include <swofty/json.hpp>

#include "paths.hpp"

namespace f1m {

namespace looks_guard {

Record parse(std::string_view text)
{
    swofty::json::Error err;
    const swofty::json::Value in = swofty::json::parse(text, &err);
    Record r;
    if (!in.is_object() || !in["state"].is_string())
        return r;
    std::string state(in["state"].as_string());
    if (state != "ok" && state != "applied" && state != "cooling")
        return r;
    r.state = state;
    r.strikes = std::clamp(static_cast<int>(in["strikes"].as_int()), 0, MAX_STRIKES);
    r.cool = std::clamp(static_cast<int>(in["cool"].as_int()), 0, MAX_STRIKES * COOL_STARTS * 4);
    r.at_ms = in["at"].as_int();
    r.unseen = std::clamp(static_cast<int>(in["unseen"].as_int()), 0, 1);
    return r;
}

std::string format(const Record &r)
{
    swofty::json::Object o;
    o["state"] = r.state;
    o["strikes"] = static_cast<int64_t>(r.strikes);
    o["cool"] = static_cast<int64_t>(r.cool);
    o["at"] = r.at_ms;
    o["unseen"] = static_cast<int64_t>(r.unseen);
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

int cool_for(int strikes) { return std::min(strikes, MAX_STRIKES) * COOL_STARTS; }

Verdict at_start(const Record &previous, bool faulted, int64_t now_ms, bool unseen)
{
    Verdict v;
    v.next = previous;
    v.next.at_ms = now_ms;
    const bool first_unseen = faulted && unseen && previous.unseen == 0;
    if (previous.state == "applied")
        v.next.unseen = first_unseen ? 1 : 0;
    if (previous.state == "applied" && faulted && !first_unseen) {
        v.next.strikes = std::min(previous.strikes + 1, MAX_STRIKES);
        v.next.cool = cool_for(v.next.strikes);
        v.next.state = "cooling";
    }
    if (v.next.state == "cooling" && v.next.cool > 0) {
        v.paused = true;
        v.reason = previous.state == "applied"
                       ? "the last session ended within " + std::to_string(TRUST_MS / 1000) + " s of a car look apply (strike " +
                             std::to_string(v.next.strikes) + "), so car looks are paused for " + std::to_string(v.next.cool) +
                             " start(s) and the cars keep the stock look"
                       : "car looks are paused after a strike (" + std::to_string(v.next.cool) +
                             " start(s) left), the cars keep the stock look";
        v.next.cool--;
        return v;
    }
    v.next.state = "ok";
    v.next.cool = 0;
    return v;
}

} // namespace looks_guard

std::string LooksGuard::start(const std::filesystem::path &native_dir, std::string_view env_value)
{
    std::error_code ec;
    if (std::filesystem::exists(native_dir / "looks.off", ec)) {
        reason_ = "looks.off is in " + utf8(native_dir) + ", so car looks are off";
        return reason_;
    }
    if (env_value == "off" || env_value == "0") {
        reason_ = "SWOFTY_F1M_LOOKS is " + std::string(env_value) + ", so car looks are off";
        return reason_;
    }
    if (dir_.empty())
        return {};
    std::filesystem::create_directories(dir_, ec);
    auto text = read_file(dir_ / "looks-guard.json", 4096);
    looks_guard::Record previous = text ? looks_guard::parse(*text) : looks_guard::Record{};
    std::error_code size_ec;
    auto flag = dir_ / "looks-fault.flag";
    const std::string marks = read_file(flag, 4096).value_or(std::string());
    bool faulted = !marks.empty();
    bool unseen = faulted && marks.find_first_not_of(looks_guard::UNSEEN) == std::string::npos;
    std::filesystem::remove(flag, size_ec);
    looks_guard::Verdict v = looks_guard::at_start(previous, faulted, wall_ ? wall_() : 0, unseen);
    record_ = v.next;
    reason_ = v.reason;
    save();
    return reason_;
}

void LooksGuard::applied()
{
    if (dir_.empty() || paused())
        return;
    record_.state = "applied";
    record_.at_ms = wall_ ? wall_() : 0;
    save();
    if (fault_flag().arm)
        fault_flag().arm(dir_ / "looks-fault.flag");
}

void LooksGuard::trusted()
{
    if (dir_.empty() || paused() || record_.state == "ok")
        return;
    if (fault_flag().disarm)
        fault_flag().disarm();
    record_.state = "ok";
    record_.strikes = 0;
    record_.cool = 0;
    record_.unseen = 0;
    record_.at_ms = wall_ ? wall_() : 0;
    save();
}

void LooksGuard::save()
{
    if (dir_.empty())
        return;
    std::ofstream f(dir_ / "looks-guard.json", std::ios::binary | std::ios::trunc);
    if (f)
        f << looks_guard::format(record_);
}

} // namespace f1m
