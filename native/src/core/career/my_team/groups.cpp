#include "core/career/my_team/my_team.hpp"

#include <cstdio>
#include <cstring>
#include <string>

#include "core/runtime/runtime.hpp"

namespace career::my_team {
namespace {

constexpr const char *kStockGroup = "f1_career_2026";
constexpr const char *kStockMode = "my_team_career_26";

std::string quoted(const std::string &s)
{
    std::string out = "\"";
    for (unsigned char c : s) {
        if (c == '"' || c == '\\') {
            out += '\\';
            out += char(c);
        } else if (c < 0x20) {
            char b[8];
            std::snprintf(b, sizeof b, "\\u%04x", c);
            out += b;
        } else {
            out += char(c);
        }
    }
    return out + "\"";
}

std::string entry(const std::string &group, const std::string &mode, const std::string &content, const std::string &owner,
                  bool stock)
{
    return "{\"group\":" + quoted(group) + ",\"mode\":" + quoted(mode) + ",\"content\":" + quoted(content) +
           ",\"owner\":" + quoted(owner) + ",\"stock\":" + (stock ? "true" : "false") + "}";
}

int groups(char *json, size_t cap, size_t *len)
{
    std::string out = "[" + entry(kStockGroup, kStockMode, "game", "", true);
    for (auto &c : runtime::career_content_my_team())
        out += "," + entry(c.data_group, c.mode, c.id, c.owner, false);
    out += "]";
    if (len)
        *len = out.size();
    if (!json || cap < out.size() + 1)
        return SWOFTY_TOO_SMALL;
    std::memcpy(json, out.c_str(), out.size() + 1);
    return SWOFTY_ASSET_OK;
}

constexpr SwoftyMyTeamGroups table = {sizeof(SwoftyMyTeamGroups), SWOFTY_MY_TEAM_GROUPS_VERSION, groups};

}
}

extern "C" __declspec(dllexport) const SwoftyMyTeamGroups *SwoftyCoreMyTeamGroups(void) { return &career::my_team::table; }
