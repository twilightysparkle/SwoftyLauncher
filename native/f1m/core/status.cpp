#include "status.hpp"

#include <memory>
#include <mutex>
#include <set>

namespace f1m {

const char *code_name(Code code)
{
    switch (code) {
    case Code::ok:
        return "ok";
    case Code::unavailable:
        return "unavailable";
    case Code::busy:
        return "busy";
    case Code::refused:
        return "refused";
    case Code::failed:
        return "failed";
    }
    return "failed";
}

std::string text(const Status &s)
{
    if (s.ok())
        return "ok";
    return std::string(code_name(s.code)) + ": " + s.reason;
}

const char *intern(std::string_view s)
{
    static std::mutex m;
    static std::set<std::string, std::less<>> *kept = new std::set<std::string, std::less<>>;
    std::lock_guard<std::mutex> lock(m);
    auto it = kept->find(s);
    if (it == kept->end())
        it = kept->emplace(s).first;
    return it->c_str();
}

SwoftyF1mStatus to_c(const Status &s)
{
    return SwoftyF1mStatus{static_cast<int>(s.code), intern(s.ok() ? std::string_view("ok") : std::string_view(s.reason))};
}

} // namespace f1m
