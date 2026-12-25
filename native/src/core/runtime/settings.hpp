#pragma once

#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

#include "swofty_api.h"

// The addon settings (settings.cpp): swofty/settings.json's options, the addon API's settings calls and the MFD rows.
void settings_attach(SwoftyApi *a, const std::wstring &dir);
size_t settings_mfd_rows();
bool settings_mfd_step(size_t row, int dir);
// The id of the addon whose code holds `from`: the addon whose dlls list that module, else the addon folder settings.json's
// plugins place it in (settings_logic.hpp dll_owner), empty when neither; and in `dll` that module's name.
std::string settings_addon(const void *from, std::string &dll);
struct SettingsAddonName {
    std::string id, name;
};
// The addons enabled in the current launch profile, with the names their manifests give them.
std::vector<SettingsAddonName> settings_addon_names();
// True when the addon with that id is enabled in the current launch profile (native or data-only).
bool settings_addon_on(const char *id);
// 1 when the addon lists a native module in settings.json, 0 when it lists none (data only), -1 when settings.json
// is not loaded or does not list it.
int settings_addon_native(const char *id);
int settings_get(const char *id, uint32_t type, SwoftySettingValue *out);
int settings_watch(const char *id, SwoftySettingFn fn, void *user);
bool settings_command(uint32_t hash);
// Changes from any writer, including a plugin and the MFD.
uint64_t settings_epoch();
// An addon option's current state index and, for each state, its text, command and value (each list when asked);
// false when the addon has no such option. The hub tab picks a state by running its command, the path ADDON SETTINGS
// takes, so the profile, the watchers and the requests file follow.
bool settings_state(const std::string &addon, const std::string &option, size_t &current, std::vector<std::string> *texts,
                    std::vector<std::string> *commands, std::vector<std::string> *values);
