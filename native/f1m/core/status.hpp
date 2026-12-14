#pragma once
#include <string>
#include <string_view>

#include <swofty_f1m_api.h>

// The answer every capability call gives (STD-native.md, Threading and errors): ok, or unavailable / busy / refused /
// failed with a reason.
namespace f1m {

enum class Code : int {
    ok = SWOFTY_F1M_OK,
    unavailable = SWOFTY_F1M_UNAVAILABLE,
    busy = SWOFTY_F1M_BUSY,
    refused = SWOFTY_F1M_REFUSED,
    failed = SWOFTY_F1M_FAILED,
};

struct Status {
    Code code = Code::ok;
    std::string reason;

    bool ok() const { return code == Code::ok; }
    static Status good() { return {}; }
    static Status unavailable(std::string why) { return {Code::unavailable, std::move(why)}; }
    static Status busy(std::string why) { return {Code::busy, std::move(why)}; }
    static Status refused(std::string why) { return {Code::refused, std::move(why)}; }
    static Status failed(std::string why) { return {Code::failed, std::move(why)}; }
};

const char *code_name(Code code);
// "ok", or "<code>: <reason>" as the bridge and the log show it.
std::string text(const Status &s);
// A copy of `s` the process keeps until it exits, for the reasons the C ABI hands out.
const char *intern(std::string_view s);
SwoftyF1mStatus to_c(const Status &s);

} // namespace f1m
