#pragma once
#include <cstdint>
#include <deque>
#include <filesystem>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include <swofty/json.hpp>
#include <swofty_f1m_api.h>

#include "arm.hpp"
#include "status.hpp"

// The plugins addons ship and the tracks they add, as the launcher's plugins.json names them (packages/core/src/games/
// f1_manager_24/plugins.rs), and which plugin a call to a table comes from.
namespace f1m {

struct Plugin {
    // Its file in swofty\native\plugins.
    std::string file;
    std::string addon, name, version;
    // The addon's folder and its data folder.
    std::string dir, data;
    swofty::json::Object options;
    // Where its image is, while it is loaded.
    uintptr_t begin = 0, end = 0;
};

struct AddedTrack {
    int64_t id = 0;
    std::string enum_name, key, addon, version, name, hash;
};

struct PluginsFile {
    std::vector<Plugin> plugins;
    std::vector<AddedTrack> tracks;
};

// plugins.json's text; nullopt, with why, when it is not in the launcher's layout.
std::optional<PluginsFile> parse_plugins(std::string_view text, std::string *why);

class Plugins {
public:
    void set(PluginsFile file, const std::vector<TrackSlot> &slots);
    size_t count() const;
    // The plugin's file name at `index`, in load order; empty past the end.
    std::string file(size_t index) const;
    // The entry of a file name; nullptr for a DLL the launcher did not put there. Entries stay for the process's life.
    const Plugin *named(std::string_view file) const;
    void loaded(const Plugin *plugin, uintptr_t begin, uintptr_t end);
    void unloaded(const Plugin *plugin);
    // The plugin whose image holds the address; nullptr for none.
    const Plugin *at(uintptr_t address) const;
    // The tracks this game has, by id. The table's pointers stay good for the process's life.
    const std::vector<SwoftyF1mTrack> &tracks() const { return tracks_; }

private:
    mutable std::mutex m_;
    std::deque<Plugin> plugins_;
    std::vector<SwoftyF1mTrack> tracks_;
};

Plugins &plugins();

// `path` inside `root`: nullopt when it is absolute, leaves the folder, or has a part Windows reads as something else.
std::optional<std::filesystem::path> inside(const std::filesystem::path &root, std::string_view path);

Status storage_read(const Plugin &p, std::string_view path, void *buf, size_t cap, size_t *len);
Status storage_write(const Plugin &p, std::string_view path, const void *data, size_t len, bool append);
Status storage_remove(const Plugin &p, std::string_view path);
Status storage_list(const Plugin &p, std::string_view dir, std::string *out);

} // namespace f1m
