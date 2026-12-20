#include "conflicts.hpp"

#include <algorithm>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <system_error>
#include <vector>

#include "net.hpp"
#include "paths.hpp"

namespace f1m {

namespace {

constexpr const char *MOD_NAME = "F1M24OnlineNative";
constexpr std::string_view UI_MODULES = "project/mods/Multiplayer/";
// A pak's index is at its end; this much of it is read.
constexpr uintmax_t PAK_TAIL = 8u << 20;

std::string lower(std::string s)
{
    for (char &c : s)
        if (c >= 'A' && c <= 'Z')
            c = static_cast<char>(c - 'A' + 'a');
    return s;
}

bool stock_or_ours(const std::string &name)
{
    std::string n = lower(name);
    return n.rfind("global.", 0) == 0 || (n.rfind("pakchunk", 0) == 0 && n.find("-windows.") != std::string::npos) ||
           n.rfind("zzzz_swofty_", 0) == 0;
}

bool pak_has(const std::filesystem::path &pak, std::string_view needle)
{
    std::error_code ec;
    uintmax_t size = std::filesystem::file_size(pak, ec);
    if (ec || size == 0)
        return false;
    uintmax_t take = std::min(size, PAK_TAIL);
    std::ifstream f(pak, std::ios::binary);
    if (!f)
        return false;
    f.seekg(static_cast<std::streamoff>(size - take));
    std::string tail(static_cast<size_t>(take), '\0');
    f.read(tail.data(), static_cast<std::streamsize>(take));
    tail.resize(static_cast<size_t>(f.gcount()));
    return tail.find(needle) != std::string::npos;
}

} // namespace

uint16_t community_port()
{
    const char *env = std::getenv("F1MP_BRIDGE_PORT");
    if (env && *env) {
        char *end = nullptr;
        long v = std::strtol(env, &end, 10);
        if (end && !*end && v > 0 && v < 65536)
            return static_cast<uint16_t>(v);
    }
    return 47624;
}

bool http_answers(uint16_t port, int timeout_ms)
{
    net::Handle h = net::connect_loopback(port, timeout_ms);
    if (h == net::INVALID)
        return false;
    static const char REQ[] = "GET /f1mp/hello HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
    bool blocked = false;
    net::send(h, REQ, sizeof REQ - 1, &blocked);
    char buf[16] = {};
    long n = net::recv(h, buf, sizeof buf - 1, &blocked);
    net::close(h);
    return n >= 7 && std::strncmp(buf, "HTTP/1.", 7) == 0;
}

Conflict find_conflict(const std::filesystem::path &exe_dir, const std::filesystem::path &paks_dir,
                       const std::function<bool(uint16_t)> &answers, uint16_t port)
{
    std::error_code ec;
    for (const char *mods : {"ue4ss/Mods", "Mods"}) {
        auto dir = exe_dir / mods / MOD_NAME;
        if (std::filesystem::is_directory(dir, ec))
            return {MOD_NAME, std::string(mods) + "/" + MOD_NAME};
    }
    for (const auto &dir : {paks_dir, paks_dir / "~mods", paks_dir / "LogicMods"}) {
        std::vector<std::filesystem::path> paks;
        for (std::filesystem::directory_iterator it(dir, ec), end; !ec && it != end; it.increment(ec)) {
            auto name = utf8(it->path().filename());
            if (it->is_regular_file(ec) && lower(utf8(it->path().extension())) == ".pak" && !stock_or_ours(name))
                paks.push_back(it->path());
        }
        std::sort(paks.begin(), paks.end());
        for (const auto &p : paks)
            if (pak_has(p, UI_MODULES))
                return {MOD_NAME, "its " + std::string(UI_MODULES) + " modules in " + utf8(p.filename())};
        ec.clear();
    }
    if (answers && answers(port))
        return {MOD_NAME, "its server answers on 127.0.0.1:" + std::to_string(port)};
    return {};
}

std::string ue4ss_reason()
{
    return "UE4SS (dwmapi.dll and the ue4ss folder in Win64) hooks the game's engine tick; multiplayer can't run live with "
           "it installed. Move them out of the Win64 folder";
}

Conflict find_ue4ss(const std::filesystem::path &exe_dir)
{
    std::error_code ec;
    bool folder = std::filesystem::is_directory(exe_dir / "ue4ss", ec);
    bool proxy = std::filesystem::is_regular_file(exe_dir / "dwmapi.dll", ec);
    if (std::filesystem::is_regular_file(exe_dir / "UE4SS.dll", ec))
        return {"UE4SS", "UE4SS.dll"};
    if (folder && std::filesystem::is_regular_file(exe_dir / "ue4ss" / "UE4SS.dll", ec))
        return {"UE4SS", "ue4ss/UE4SS.dll"};
    if (folder && proxy)
        return {"UE4SS", "dwmapi.dll and ue4ss/"};
    return {};
}

} // namespace f1m
