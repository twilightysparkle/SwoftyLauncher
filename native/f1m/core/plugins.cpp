#include "plugins.hpp"

#include <algorithm>
#include <cstdio>
#include <system_error>

#include "log.hpp"
#include "paths.hpp"

namespace f1m {

namespace {

bool plain_name(std::string_view s)
{
    return !s.empty() && s != "." && s != ".." && s.find_first_of("/\\:") == std::string_view::npos;
}

std::string str(const swofty::json::Value &v) { return std::string(v.as_string()); }

std::filesystem::path root_of(const Plugin &p) { return from_utf8(p.data); }

Status no_path(std::string_view path)
{
    return Status::refused("\"" + std::string(path) + "\" is not a path inside the addon's data folder");
}

} // namespace

std::optional<PluginsFile> parse_plugins(std::string_view text, std::string *why)
{
    auto fail = [&](std::string w) -> std::optional<PluginsFile> {
        if (why)
            *why = std::move(w);
        return std::nullopt;
    };
    swofty::json::Error err;
    const swofty::json::Value doc = swofty::json::parse(text, &err);
    if (!err.ok())
        return fail("not JSON: " + err.message);
    if (doc["schema"].as_int(-1) != 1)
        return fail("schema is not 1");
    PluginsFile out;
    if (const auto *list = doc["plugins"].if_array())
        for (const auto &e : *list) {
            Plugin p;
            p.file = str(e["file"]);
            p.addon = str(e["addon"]);
            p.name = str(e["name"]);
            p.version = str(e["version"]);
            p.dir = str(e["dir"]);
            p.data = str(e["data"]);
            if (const auto *o = e["options"].if_object())
                p.options = *o;
            if (!plain_name(p.file) || p.addon.empty())
                return fail("a plugin has no file name or no addon");
            out.plugins.push_back(std::move(p));
        }
    if (const auto *list = doc["tracks"].if_array())
        for (const auto &e : *list) {
            AddedTrack t;
            t.id = e["id"].as_int(-1);
            t.enum_name = str(e["enum"]);
            t.key = str(e["key"]);
            t.addon = str(e["addon"]);
            t.version = str(e["version"]);
            t.name = str(e["name"]);
            t.hash = str(e["hash"]);
            if (t.id < 0 || t.id > 127 || t.key.empty())
                return fail("a track has no id or no key");
            out.tracks.push_back(std::move(t));
        }
    return out;
}

void Plugins::set(PluginsFile file, const std::vector<TrackSlot> &slots)
{
    std::lock_guard<std::mutex> lock(m_);
    plugins_.clear();
    for (auto &p : file.plugins)
        plugins_.push_back(std::move(p));
    tracks_.clear();
    for (const auto &t : file.tracks) {
        const bool here = std::any_of(slots.begin(), slots.end(), [&](const TrackSlot &s) { return s.id == t.id; });
        if (here)
            tracks_.push_back({static_cast<int32_t>(t.id), intern(t.key), intern(t.enum_name), intern(t.name), intern(t.addon),
                               intern(t.version), intern(t.hash)});
    }
    std::sort(tracks_.begin(), tracks_.end(), [](const auto &a, const auto &b) { return a.id < b.id; });
}

size_t Plugins::count() const
{
    std::lock_guard<std::mutex> lock(m_);
    return plugins_.size();
}

std::string Plugins::file(size_t index) const
{
    std::lock_guard<std::mutex> lock(m_);
    return index < plugins_.size() ? plugins_[index].file : std::string();
}

const Plugin *Plugins::named(std::string_view file) const
{
    std::lock_guard<std::mutex> lock(m_);
    for (const auto &p : plugins_)
        if (p.file == file)
            return &p;
    return nullptr;
}

void Plugins::loaded(const Plugin *plugin, uintptr_t begin, uintptr_t end)
{
    std::lock_guard<std::mutex> lock(m_);
    for (auto &p : plugins_)
        if (&p == plugin) {
            p.begin = begin;
            p.end = end;
        }
}

void Plugins::unloaded(const Plugin *plugin) { loaded(plugin, 0, 0); }

const Plugin *Plugins::at(uintptr_t address) const
{
    std::lock_guard<std::mutex> lock(m_);
    for (const auto &p : plugins_)
        if (p.end && address >= p.begin && address < p.end)
            return &p;
    return nullptr;
}

Plugins &plugins()
{
    static Plugins *p = new Plugins;
    return *p;
}

std::optional<std::filesystem::path> inside(const std::filesystem::path &root, std::string_view path)
{
    if (root.empty())
        return std::nullopt;
    std::filesystem::path out = root;
    while (!path.empty()) {
        const auto slash = path.find('/');
        const auto part = path.substr(0, slash);
        // Windows drops a trailing dot or space, so "..  " would be "..".
        if (!plain_name(part) || part.back() == '.' || part.back() == ' ' || part.find('\0') != std::string_view::npos)
            return std::nullopt;
        out /= from_utf8(part);
        if (slash == std::string_view::npos)
            break;
        path.remove_prefix(slash + 1);
    }
    return out;
}

Status storage_read(const Plugin &p, std::string_view path, void *buf, size_t cap, size_t *len)
{
    if (len)
        *len = 0;
    const auto at = path.empty() ? std::nullopt : inside(root_of(p), path);
    if (!at)
        return no_path(path);
    std::error_code ec;
    if (!std::filesystem::is_regular_file(*at, ec))
        return Status::failed("no file " + std::string(path));
    const auto size = std::filesystem::file_size(*at, ec);
    if (ec)
        return Status::failed(std::string(path) + ": " + ec.message());
    if (len)
        *len = static_cast<size_t>(size);
    if (!buf || !cap)
        return Status::good();
    std::ifstream f(*at, std::ios::binary);
    f.read(static_cast<char *>(buf), static_cast<std::streamsize>(std::min<uintmax_t>(cap, size)));
    return f.bad() || !f.is_open() ? Status::failed("could not read " + std::string(path)) : Status::good();
}

Status storage_write(const Plugin &p, std::string_view path, const void *data, size_t len, bool append)
{
    const auto at = path.empty() ? std::nullopt : inside(root_of(p), path);
    if (!at)
        return no_path(path);
    if (len && !data)
        return Status::refused("no data");
    std::error_code ec;
    std::filesystem::create_directories(at->parent_path(), ec);
    std::filesystem::path to = *at;
    if (!append)
        to += ".swofty-new";
    {
        std::ofstream f(to, std::ios::binary | (append ? std::ios::app : std::ios::trunc));
        if (len)
            f.write(static_cast<const char *>(data), static_cast<std::streamsize>(len));
        f.flush();
        if (!f) {
            f.close();
            if (!append)
                std::filesystem::remove(to, ec);
            return Status::failed("could not write " + std::string(path));
        }
    }
    if (append)
        return Status::good();
    std::filesystem::rename(to, *at, ec);
    if (!ec)
        return Status::good();
    const std::string why = ec.message();
    std::filesystem::remove(to, ec);
    return Status::failed("could not write " + std::string(path) + ": " + why);
}

Status storage_remove(const Plugin &p, std::string_view path)
{
    const auto at = path.empty() ? std::nullopt : inside(root_of(p), path);
    if (!at)
        return no_path(path);
    std::error_code ec;
    if (std::filesystem::remove(*at, ec))
        return Status::good();
    return Status::failed(ec ? std::string(path) + ": " + ec.message() : "no file " + std::string(path));
}

Status storage_list(const Plugin &p, std::string_view dir, std::string *out)
{
    const auto at = inside(root_of(p), dir);
    if (!at)
        return no_path(dir);
    std::vector<std::string> names;
    std::error_code ec;
    for (std::filesystem::directory_iterator it(*at, ec), end; !ec && it != end; it.increment(ec)) {
        std::error_code one;
        names.push_back(utf8(it->path().filename()) + (it->is_directory(one) ? "/" : ""));
    }
    std::sort(names.begin(), names.end());
    out->clear();
    for (const auto &n : names)
        *out += n + "\n";
    return Status::good();
}

} // namespace f1m
