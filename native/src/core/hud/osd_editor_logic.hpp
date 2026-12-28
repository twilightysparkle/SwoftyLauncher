#pragma once

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <map>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>
#include <utility>
#include <vector>

#include "core/hud/slots_logic.hpp"
#include "core/runtime/json.hpp"

// The OSD editor's model without the game: session profiles, element keys, preset layers and their composition,
// the layer file, and the canvas geometry (HUD units to pixels, hit tests, snapping). osd_editor.cpp reads and writes
// the game's HUD customisation data with it; native/test/osd_editor_test.cpp tests it on the host.
namespace hud::osd {

inline constexpr char PLAYER_OPTION[] = "hud_editor";

enum class Toggle : uint8_t { unset, off, on };

struct Gate {
    bool on;
    const char *why;
};

constexpr Gate editor_gate(bool env_disabled, Toggle player)
{
    if (env_disabled)
        return {false, "off: SWOFTY_OSD_EDITOR=0"};
    if (player == Toggle::off)
        return {false, "off: settings (hud_editor)"};
    return {true, "on"};
}

inline constexpr int PROFILES = 5;

struct ProfileInfo {
    const char *layout, *label;
};

inline constexpr ProfileInfo kProfiles[PROFILES] = {
    {"practice", "PRACTICE"},     {"qualifying", "QUALIFYING"},   {"race", "RACE"},
    {"time_trial", "TIME TRIAL"}, {"elimination", "ELIMINATION"},
};

inline int profile_of(std::string_view layout)
{
    for (int i = 0; i < PROFILES; i++)
        if (layout == kProfiles[i].layout)
            return i;
    return -1;
}

inline uint32_t djb2(std::string_view s)
{
    uint32_t h = 5381;
    for (unsigned char c : s)
        h = h * 33 + c;
    return h;
}

inline uint32_t element_key(std::string_view layout, std::string_view component)
{
    std::string s(layout);
    s.append(component);
    return djb2(s);
}

inline constexpr std::string_view COMPONENT_LABEL = "lng_hud_component_";
inline constexpr std::string_view LAYOUT_LABEL = "lng_hud_layout_";

inline std::string after_prefix(std::string_view label, std::string_view prefix)
{
    if (label.size() <= prefix.size() || label.substr(0, prefix.size()) != prefix)
        return {};
    return std::string(label.substr(prefix.size()));
}

// The layout an element of the editor's list belongs to: the one whose djb2(layout + component) is its key.
inline int profile_of_key(uint32_t key, std::string_view component)
{
    for (int i = 0; i < PROFILES; i++)
        if (element_key(kProfiles[i].layout, component) == key)
            return i;
    return -1;
}

inline bool addon_slot(std::string_view component) { return component.substr(0, 7) == "swofty_"; }

inline std::string pretty(std::string_view component)
{
    std::string_view c = component;
    if (addon_slot(c)) {
        c.remove_prefix(7);
        size_t a = c.find('_');
        size_t b = a == std::string_view::npos ? a : c.find('_', a + 1);
        if (b != std::string_view::npos && b + 1 < c.size())
            c.remove_prefix(b + 1);
    }
    std::string out;
    bool up = true;
    for (char ch : c) {
        if (ch == '_') {
            out += ' ';
            up = true;
            continue;
        }
        out += up && ch >= 'a' && ch <= 'z' ? char(ch - 'a' + 'A') : ch;
        up = false;
    }
    return out;
}

struct Place {
    float x = 0, y = 0, opacity = 1, scale = 1;
    bool enabled = true;
};

enum Field : uint8_t { POS = 1, SHOWN = 2, OPACITY = 4, SCALE = 8, ALL = 15 };

struct Patch {
    uint8_t fields = 0;
    Place p;
};

using Patches = std::map<std::string, Patch>;
using Places = std::map<std::string, Place>;

inline constexpr float EPS = 0.002f;

inline bool close_to(float a, float b, float eps = EPS) { return std::fabs(a - b) <= eps; }

inline void apply(Place &to, const Patch &patch)
{
    if (patch.fields & POS) {
        to.x = patch.p.x;
        to.y = patch.p.y;
    }
    if (patch.fields & SHOWN)
        to.enabled = patch.p.enabled;
    if (patch.fields & OPACITY)
        to.opacity = patch.p.opacity;
    if (patch.fields & SCALE)
        to.scale = patch.p.scale;
}

inline void merge(Patch &into, const Patch &more)
{
    apply(into.p, more);
    into.fields |= more.fields;
}

inline Patch between(const Place &from, const Place &to, float eps = EPS)
{
    Patch d;
    d.p = to;
    if (!close_to(from.x, to.x, eps) || !close_to(from.y, to.y, eps))
        d.fields |= POS;
    if (from.enabled != to.enabled)
        d.fields |= SHOWN;
    if (!close_to(from.opacity, to.opacity, eps))
        d.fields |= OPACITY;
    if (!close_to(from.scale, to.scale, eps))
        d.fields |= SCALE;
    return d;
}

inline bool same(const Place &a, const Place &b, float eps = EPS) { return between(a, b, eps).fields == 0; }

inline Place clamped(Place p)
{
    p.opacity = std::clamp(p.opacity, 0.0f, 1.0f);
    p.scale = std::clamp(p.scale, 0.5f, 2.0f);
    return p;
}

// Where an element the game links to a group element goes when that one is placed at `leader`. As in the game's own
// editor it keeps its distance to the group element and takes a changed size, opacity or visibility from it.
inline Place follow(const Place &leader, const Place &leader_from, const Place &from)
{
    Place p = from;
    p.x += leader.x - leader_from.x;
    p.y += leader.y - leader_from.y;
    uint8_t changed = between(leader_from, leader, 0).fields;
    if (changed & SHOWN)
        p.enabled = leader.enabled;
    if (changed & OPACITY)
        p.opacity = leader.opacity;
    if (changed & SCALE)
        p.scale = leader.scale;
    return p;
}

struct Preset {
    std::string id, name;
    Patches items;
};

struct Layer {
    std::string preset;
    bool on = true;
};

// A profile's stack above the game default, bottom first, and its unsaved edits, which sit above every layer.
struct Profile {
    std::vector<Layer> layers;
    Patches edits;
};

// The elements each session tab hides from the editor's canvas so the ones under them can be worked on. Hidden is not
// an edit: it stays out of undo, presets and the HUD in a session, and the layer file keeps it between openings.
using Hidden = std::array<std::set<std::string>, PROFILES>;

struct Library {
    std::vector<Preset> presets;
    std::array<Profile, PROFILES> profiles;
    Hidden hidden;
    int next_id = 1;
};

inline bool is_hidden(const Library &lib, int profile, const std::string &comp)
{
    return profile >= 0 && profile < PROFILES && lib.hidden[size_t(profile)].count(comp);
}

inline bool set_hidden(Library &lib, int profile, const std::string &comp, bool hide)
{
    if (profile < 0 || profile >= PROFILES || comp.empty())
        return false;
    auto &h = lib.hidden[size_t(profile)];
    return hide ? h.insert(comp).second : h.erase(comp) > 0;
}

struct ElementKey {
    uint32_t key = 0;
    std::string comp;
    int profile = -1;
};

// The game's linked elements among those the editor knows. A linked element is placed and hidden with its group
// element and is not one of its own in the editor.
struct Links {
    std::unordered_map<uint32_t, std::vector<uint32_t>> of;
    std::unordered_map<uint32_t, uint32_t> leader;

    bool operator==(const Links &o) const { return of == o.of; }
    bool follows(uint32_t key) const { return leader.count(key) != 0; }
};

inline Links links_of(const std::unordered_map<uint32_t, std::vector<uint32_t>> &table, const std::vector<ElementKey> &elems)
{
    Links out;
    for (const ElementKey &e : elems) {
        auto it = table.find(e.key);
        if (it == table.end())
            continue;
        for (uint32_t k : it->second)
            if (k != e.key && !table.count(k) && out.leader.emplace(k, e.key).second)
                out.of[e.key].push_back(k);
    }
    return out;
}

// The linked elements' new places once the element `key` moved from `was` to `now`. One that still sits at its default
// while the group element does not was left behind by an older version, which wrote the group element alone: it joins the
// group again. One with a place of its own keeps its distance. `live` and `defaults` look a key up in the game's two
// maps: bool(uint32_t, Place &).
template <class Live, class Defaults>
std::vector<std::pair<uint32_t, Place>> linked_places(const Links &links, uint32_t key, const Place &was, const Place &now,
                                                      const Live &live, const Defaults &defaults)
{
    std::vector<std::pair<uint32_t, Place>> out;
    auto it = links.of.find(key);
    if (it == links.of.end())
        return out;
    Place leader_from;
    bool moved = defaults(key, leader_from) && !same(was, leader_from);
    for (uint32_t k : it->second) {
        Place at, from;
        if (!live(k, at))
            continue;
        out.push_back({k, moved && defaults(k, from) && same(at, from) ? follow(now, leader_from, from) : follow(now, was, at)});
    }
    return out;
}

// What hiding asks of the game while the editor is open: the keys of hidden stock elements, whose art the editor
// draws at no opacity, and of hidden addon slots, whose read tells the addon to draw nothing.
struct HiddenKeys {
    std::vector<uint32_t> stock, slots;

    bool empty() const { return stock.empty() && slots.empty(); }
    bool operator==(const HiddenKeys &o) const { return stock == o.stock && slots == o.slots; }
};

inline HiddenKeys hidden_keys(const Library &lib, const std::vector<ElementKey> &elems, const Links &links = {})
{
    HiddenKeys out;
    for (const ElementKey &e : elems) {
        if (links.follows(e.key) || !is_hidden(lib, e.profile, e.comp))
            continue;
        (addon_slot(e.comp) ? out.slots : out.stock).push_back(e.key);
        if (auto it = links.of.find(e.key); it != links.of.end())
            out.stock.insert(out.stock.end(), it->second.begin(), it->second.end());
    }
    std::sort(out.stock.begin(), out.stock.end());
    std::sort(out.slots.begin(), out.slots.end());
    return out;
}

inline const Preset *find(const Library &lib, const std::string &id)
{
    for (const Preset &p : lib.presets)
        if (p.id == id)
            return &p;
    return nullptr;
}

inline Preset *find(Library &lib, const std::string &id)
{
    for (Preset &p : lib.presets)
        if (p.id == id)
            return &p;
    return nullptr;
}

// The places the HUD uses for a profile: the game default, then each layer that is on from the bottom up, each
// overriding the fields it defines for the elements it covers, then the profile's edits.
inline Places compose(const Places &defaults, const Library &lib, int profile, bool with_edits = true)
{
    Places out = defaults;
    if (profile < 0 || profile >= PROFILES)
        return out;
    const Profile &pr = lib.profiles[size_t(profile)];
    for (const Layer &l : pr.layers) {
        const Preset *p = l.on ? find(lib, l.preset) : nullptr;
        if (!p)
            continue;
        for (const auto &[comp, patch] : p->items) {
            auto it = out.find(comp);
            if (it != out.end())
                apply(it->second, patch);
        }
    }
    if (with_edits)
        for (const auto &[comp, patch] : pr.edits) {
            auto it = out.find(comp);
            if (it != out.end())
                apply(it->second, patch);
        }
    return out;
}

// What `live` changes on top of `under`: one patch per element with the fields that differ.
inline Patches diff(const Places &live, const Places &under, float eps = EPS)
{
    Patches out;
    for (const auto &[comp, place] : live) {
        auto it = under.find(comp);
        if (it == under.end())
            continue;
        Patch d = between(it->second, place, eps);
        if (d.fields)
            out[comp] = d;
    }
    return out;
}

// The edits that keep a profile's live places once the layers below them compose: called when the editor opens,
// so changes made outside the editor's layers (the game's own controls, an older file) become edits.
inline void reconcile(Library &lib, int profile, const Places &defaults, const Places &live)
{
    if (profile < 0 || profile >= PROFILES)
        return;
    lib.profiles[size_t(profile)].edits = diff(live, compose(defaults, lib, profile, false));
}

// The fields of an element that a profile's layers that are on set.
inline uint8_t covered(const Library &lib, int profile, const std::string &comp)
{
    uint8_t fields = 0;
    if (profile < 0 || profile >= PROFILES)
        return fields;
    for (const Layer &l : lib.profiles[size_t(profile)].layers) {
        const Preset *p = l.on ? find(lib, l.preset) : nullptr;
        if (!p)
            continue;
        auto it = p->items.find(comp);
        if (it != p->items.end())
            fields |= it->second.fields;
    }
    return fields;
}

// The bottom of a profile's stack when the editor opens: the game default with what the game's map holds for every
// field no layer sets (a placement saved by the game's own editor or before the layers existed). The saved HUD is
// not an unsaved edit; only where the map contradicts a field a layer sets does reconcile find one.
inline Places base_of(const Places &defaults, const Library &lib, int profile, const Places &live)
{
    Places base = defaults;
    Places composed = compose(defaults, lib, profile, false);
    for (auto &[comp, place] : base) {
        auto l = live.find(comp);
        auto c = composed.find(comp);
        if (l == live.end() || c == composed.end())
            continue;
        Patch take;
        take.fields = uint8_t(between(c->second, l->second).fields & ~covered(lib, profile, comp));
        take.p = l->second;
        apply(place, take);
    }
    return base;
}

// How many elements a base places away from the game default.
inline size_t moved_from(const Places &base, const Places &defaults) { return diff(base, defaults).size(); }

// Closing without saving: the preset layers go back to what they were when the editor opened; what the eye hid stays.
inline void discard(Library &lib, const Library &at_open)
{
    Hidden hidden = std::move(lib.hidden);
    lib = at_open;
    lib.hidden = std::move(hidden);
}

// Names by session tab, at most `most` of them.
struct TabNames {
    size_t most, named = 0, more = 0;
    std::string out;
    int tab = -1;

    void add(int profile, const std::string &name)
    {
        if (named >= most) {
            more++;
            return;
        }
        named++;
        if (profile != tab)
            out += (out.empty() ? "" : "; ") + std::string(kProfiles[profile].label) + ": ";
        else
            out += ", ";
        tab = profile;
        out += name;
    }

    std::string text() const { return more ? out + "; " + std::to_string(more) + " more" : out; }
};

// What the log says when the editor closes: the elements each session tab switched on or off, moved or resized since it
// opened (`shown`), then the addon elements a session takes from another tab's entry, with whether that one is on.
// The second is slots::pick's rule over the game's entries (`entries`) with the default the addon reads its slot with
// (`reads`); a slot nothing has read is left out, as its rule is not known. Each part has its own limit.
inline std::string close_summary(const std::array<Places, PROFILES> &opened, const std::array<Places, PROFILES> &shown,
                                 const std::array<Places, PROFILES> &entries, const std::map<std::string, slots::Default> &reads,
                                 size_t most = 12, size_t most_taken = 6)
{
    TabNames changed{most}, taken{most_taken};
    for (int p = 0; p < PROFILES; p++) {
        for (const auto &[comp, now] : shown[size_t(p)]) {
            auto was = opened[size_t(p)].find(comp);
            if (was == opened[size_t(p)].end())
                continue;
            const Patch d = between(was->second, now);
            std::string what;
            auto also = [&](const char *word) { what += (what.empty() ? "" : ", ") + std::string(word); };
            if (d.fields & SHOWN)
                also(now.enabled ? "on" : "off");
            if (d.fields & POS)
                also("moved");
            if (d.fields & SCALE)
                also("resized");
            if (!what.empty())
                changed.add(p, comp + " (" + what + ")");
        }
    }
    for (int p = 0; p < PROFILES; p++) {
        for (const auto &[comp, now] : shown[size_t(p)]) {
            auto read = reads.find(comp);
            if (read == reads.end())
                continue;
            auto placed = [&](int tab) {
                auto it = entries[size_t(tab)].find(comp);
                if (it == entries[size_t(tab)].end())
                    return false;
                const Place &at = it->second;
                return slots::placed({true, at.x, at.y, at.opacity, at.scale, at.enabled}, read->second);
            };
            if (placed(p))
                continue;
            for (const char *layout : slots::kLayouts) {
                const int from = profile_of(layout);
                if (from == p || !placed(from))
                    continue;
                taken.add(p, comp + " (" + kProfiles[from].label + "'s, " +
                                 (entries[size_t(from)].at(comp).enabled ? "on" : "off") + ")");
                break;
            }
        }
    }
    std::string out = changed.text();
    if (taken.named)
        out += (out.empty() ? "" : ". ") + std::string("Placements taken from another tab: ") + taken.text();
    return out;
}

inline std::string new_id(Library &lib)
{
    for (;;) {
        std::string id = "p" + std::to_string(lib.next_id++);
        if (!find(lib, id))
            return id;
    }
}

inline std::string unique_name(const Library &lib, const std::string &base)
{
    auto taken = [&](const std::string &n) {
        for (const Preset &p : lib.presets)
            if (p.name == n)
                return true;
        return false;
    };
    if (!taken(base))
        return base;
    for (int i = 2;; i++) {
        std::string n = base + " " + std::to_string(i);
        if (!taken(n))
            return n;
    }
}

// Moves a profile's edits into a new preset on top of its stack; the composed places do not change.
inline std::string save_edits(Library &lib, int profile, const std::string &name)
{
    if (profile < 0 || profile >= PROFILES || lib.profiles[size_t(profile)].edits.empty())
        return {};
    Profile &pr = lib.profiles[size_t(profile)];
    Preset p;
    p.id = new_id(lib);
    p.name = unique_name(lib, name.empty() ? std::string("Preset") : name);
    p.items = pr.edits;
    pr.edits.clear();
    pr.layers.push_back({p.id, true});
    lib.presets.push_back(std::move(p));
    return lib.presets.back().id;
}

inline bool used(const Library &lib, const std::string &id)
{
    for (const Profile &pr : lib.profiles)
        for (const Layer &l : pr.layers)
            if (l.preset == id)
                return true;
    return false;
}

// Takes a layer off a profile's stack. A preset no stack uses any more is deleted.
inline bool remove_layer(Library &lib, int profile, size_t i)
{
    if (profile < 0 || profile >= PROFILES)
        return false;
    auto &ls = lib.profiles[size_t(profile)].layers;
    if (i >= ls.size())
        return false;
    std::string id = ls[i].preset;
    ls.erase(ls.begin() + long(i));
    if (!used(lib, id))
        lib.presets.erase(std::remove_if(lib.presets.begin(), lib.presets.end(), [&](const Preset &p) { return p.id == id; }),
                          lib.presets.end());
    return true;
}

inline bool move_layer(Library &lib, int profile, size_t i, int dir)
{
    if (profile < 0 || profile >= PROFILES)
        return false;
    auto &ls = lib.profiles[size_t(profile)].layers;
    long j = long(i) + dir;
    if (i >= ls.size() || j < 0 || j >= long(ls.size()))
        return false;
    std::swap(ls[i], ls[size_t(j)]);
    return true;
}

inline bool add_layer(Library &lib, int profile, const std::string &id)
{
    if (profile < 0 || profile >= PROFILES || !find(lib, id))
        return false;
    auto &ls = lib.profiles[size_t(profile)].layers;
    for (const Layer &l : ls)
        if (l.preset == id)
            return false;
    ls.push_back({id, true});
    return true;
}

// Makes `to` look like `from`: the same layers, and edits that put every element both layouts have where `from`
// composes it, over `to`'s own game default.
inline void copy_profile(Library &lib, int from, int to, const Places &from_composed, const Places &to_defaults)
{
    if (from < 0 || from >= PROFILES || to < 0 || to >= PROFILES || from == to)
        return;
    lib.profiles[size_t(to)].layers = lib.profiles[size_t(from)].layers;
    Places want;
    for (const auto &[comp, place] : to_defaults) {
        auto it = from_composed.find(comp);
        if (it != from_composed.end())
            want[comp] = it->second;
    }
    lib.profiles[size_t(to)].edits = diff(want, compose(to_defaults, lib, to, false));
}

inline bool same(const Patches &a, const Patches &b)
{
    if (a.size() != b.size())
        return false;
    auto j = b.cbegin();
    for (auto i = a.cbegin(); i != a.cend(); ++i, ++j)
        if (i->first != j->first || i->second.fields != j->second.fields || !same(i->second.p, j->second.p))
            return false;
    return true;
}

// One session tab's state for undo: its stack and edits, and the presets its layers use as they were.
struct Snapshot {
    Profile profile;
    std::vector<Preset> presets;
};

inline Snapshot snapshot_of(const Library &lib, int profile)
{
    Snapshot s;
    if (profile < 0 || profile >= PROFILES)
        return s;
    s.profile = lib.profiles[size_t(profile)];
    for (const Layer &l : s.profile.layers)
        if (const Preset *p = find(lib, l.preset))
            s.presets.push_back(*p);
    return s;
}

inline bool same(const Snapshot &a, const Snapshot &b)
{
    if (a.profile.layers.size() != b.profile.layers.size() || a.presets.size() != b.presets.size() ||
        !same(a.profile.edits, b.profile.edits))
        return false;
    for (size_t i = 0; i < a.profile.layers.size(); i++)
        if (a.profile.layers[i].preset != b.profile.layers[i].preset || a.profile.layers[i].on != b.profile.layers[i].on)
            return false;
    for (size_t i = 0; i < a.presets.size(); i++)
        if (a.presets[i].id != b.presets[i].id || a.presets[i].name != b.presets[i].name ||
            !same(a.presets[i].items, b.presets[i].items))
            return false;
    return true;
}

// Puts a tab back as a snapshot had it. The presets it used come back as they were (a deleted one is added again),
// and a preset only its newer layers used is deleted once no stack uses it, as removing a layer does.
inline void restore(Library &lib, int profile, const Snapshot &s)
{
    if (profile < 0 || profile >= PROFILES)
        return;
    std::vector<std::string> had;
    for (const Layer &l : lib.profiles[size_t(profile)].layers)
        had.push_back(l.preset);
    lib.profiles[size_t(profile)] = s.profile;
    for (const Preset &p : s.presets) {
        if (Preset *cur = find(lib, p.id)) {
            cur->name = p.name;
            cur->items = p.items;
        } else {
            lib.presets.push_back(p);
        }
    }
    for (const std::string &id : had)
        if (!used(lib, id))
            lib.presets.erase(std::remove_if(lib.presets.begin(), lib.presets.end(), [&](const Preset &p) { return p.id == id; }),
                              lib.presets.end());
}

inline constexpr size_t HISTORY_MAX = 100;

// The undo and redo steps of each session tab. A change records the state before it; a gesture (a drag) records the
// state at its start once, when it ends, if it changed anything.
struct History {
    std::array<std::vector<Snapshot>, PROFILES> undos, redos;
    std::array<bool, PROFILES> open{};
    std::array<Snapshot, PROFILES> start;

    static bool valid(int p) { return p >= 0 && p < PROFILES; }

    void clear() { *this = History{}; }

    size_t undo_count(int p) const { return valid(p) ? undos[size_t(p)].size() : 0; }
    size_t redo_count(int p) const { return valid(p) ? redos[size_t(p)].size() : 0; }
    bool in_gesture(int p) const { return valid(p) && open[size_t(p)]; }

    void record(int p, Snapshot before)
    {
        if (!valid(p))
            return;
        auto &u = undos[size_t(p)];
        if (u.size() >= HISTORY_MAX)
            u.erase(u.begin());
        u.push_back(std::move(before));
        redos[size_t(p)].clear();
    }

    void change(int p, Snapshot before, const Snapshot &after)
    {
        if (!same(before, after))
            record(p, std::move(before));
    }

    void end_all(const Library &lib)
    {
        for (int p = 0; p < PROFILES; p++)
            if (open[size_t(p)]) {
                open[size_t(p)] = false;
                change(p, std::move(start[size_t(p)]), snapshot_of(lib, p));
            }
    }

    void begin(const Library &lib, int p)
    {
        end_all(lib);
        if (!valid(p))
            return;
        open[size_t(p)] = true;
        start[size_t(p)] = snapshot_of(lib, p);
    }

    bool undo(Library &lib, int p)
    {
        end_all(lib);
        if (!valid(p) || undos[size_t(p)].empty())
            return false;
        redos[size_t(p)].push_back(snapshot_of(lib, p));
        restore(lib, p, undos[size_t(p)].back());
        undos[size_t(p)].pop_back();
        return true;
    }

    bool redo(Library &lib, int p)
    {
        end_all(lib);
        if (!valid(p) || redos[size_t(p)].empty())
            return false;
        undos[size_t(p)].push_back(snapshot_of(lib, p));
        restore(lib, p, redos[size_t(p)].back());
        redos[size_t(p)].pop_back();
        return true;
    }
};

inline std::string json_str(std::string_view s)
{
    std::string o = "\"";
    for (unsigned char c : s) {
        if (c == '"' || c == '\\') {
            o += '\\';
            o += char(c);
        } else if (c == '\n') {
            o += "\\n";
        } else if (c < 0x20) {
            char b[8];
            std::snprintf(b, sizeof b, "\\u%04x", c);
            o += b;
        } else {
            o += char(c);
        }
    }
    return o + "\"";
}

inline std::string json_num(float v)
{
    char b[32];
    std::snprintf(b, sizeof b, "%.4f", double(v));
    std::string s = b;
    while (s.size() > 1 && s.back() == '0')
        s.pop_back();
    if (!s.empty() && s.back() == '.')
        s.pop_back();
    return s == "-0" ? "0" : s;
}

inline std::string patch_json(const Patch &p)
{
    std::string o = "{";
    auto put = [&](const std::string &kv) { o += (o.size() > 1 ? "," : "") + kv; };
    if (p.fields & POS) {
        put("\"x\":" + json_num(p.p.x));
        put("\"y\":" + json_num(p.p.y));
    }
    if (p.fields & SHOWN)
        put(std::string("\"enabled\":") + (p.p.enabled ? "true" : "false"));
    if (p.fields & OPACITY)
        put("\"opacity\":" + json_num(p.p.opacity));
    if (p.fields & SCALE)
        put("\"scale\":" + json_num(p.p.scale));
    return o + "}";
}

inline std::string patches_json(const Patches &ps, const char *indent)
{
    std::string o = "{";
    bool first = true;
    for (const auto &[comp, p] : ps) {
        o += first ? "\n" : ",\n";
        o += indent;
        o += "  " + json_str(comp) + ": " + patch_json(p);
        first = false;
    }
    if (!first) {
        o += "\n";
        o += indent;
    }
    return o + "}";
}

inline std::string to_json(const Library &lib)
{
    std::string o = "{\n  \"schema\": 1,\n  \"next_id\": " + std::to_string(lib.next_id) + ",\n  \"presets\": [";
    for (size_t i = 0; i < lib.presets.size(); i++) {
        const Preset &p = lib.presets[i];
        o += i ? ",\n" : "\n";
        o += "    {\"id\": " + json_str(p.id) + ", \"name\": " + json_str(p.name) +
             ", \"items\": " + patches_json(p.items, "    ") + "}";
    }
    o += lib.presets.empty() ? "],\n" : "\n  ],\n";
    o += "  \"profiles\": {";
    for (int i = 0; i < PROFILES; i++) {
        const Profile &pr = lib.profiles[size_t(i)];
        o += i ? ",\n" : "\n";
        o += std::string("    ") + json_str(kProfiles[i].layout) + ": {\"layers\": [";
        for (size_t k = 0; k < pr.layers.size(); k++)
            o += (k ? ", " : "") + std::string("{\"preset\": ") + json_str(pr.layers[k].preset) +
                 ", \"on\": " + (pr.layers[k].on ? "true" : "false") + "}";
        o += "], \"edits\": " + patches_json(pr.edits, "    ");
        const auto &hid = lib.hidden[size_t(i)];
        if (!hid.empty()) {
            o += ", \"hidden\": [";
            bool first = true;
            for (const std::string &c : hid) {
                o += (first ? "" : ", ") + json_str(c);
                first = false;
            }
            o += "]";
        }
        o += "}";
    }
    return o + "\n  }\n}\n";
}

inline bool patch_of(const json::Value &v, Patch &out)
{
    if (v.type != json::Value::Obj)
        return false;
    out = {};
    const json::Value &x = v["x"], &y = v["y"], &en = v["enabled"], &op = v["opacity"], &sc = v["scale"];
    if (x.type == json::Value::Num && y.type == json::Value::Num) {
        out.fields |= POS;
        out.p.x = float(x.n);
        out.p.y = float(y.n);
    }
    if (en.type == json::Value::Bool) {
        out.fields |= SHOWN;
        out.p.enabled = en.b;
    }
    if (op.type == json::Value::Num) {
        out.fields |= OPACITY;
        out.p.opacity = std::clamp(float(op.n), 0.0f, 1.0f);
    }
    if (sc.type == json::Value::Num) {
        out.fields |= SCALE;
        out.p.scale = std::clamp(float(sc.n), 0.5f, 2.0f);
    }
    return out.fields != 0;
}

inline void patches_of(const json::Value &v, Patches &out)
{
    out.clear();
    if (v.type != json::Value::Obj)
        return;
    for (const auto &[comp, pv] : v.o) {
        Patch p;
        if (!comp.empty() && patch_of(pv, p))
            out[comp] = p;
    }
}

inline bool from_json(const std::string &text, Library &out, std::string &why)
{
    json::Value root;
    if (!json::parse(text, root) || root.type != json::Value::Obj) {
        why = "not a JSON object";
        return false;
    }
    if (root["schema"].num(0) != 1) {
        why = "schema " + std::to_string(root["schema"].num(0)) + " is not 1";
        return false;
    }
    Library lib;
    lib.next_id = int(std::max<long long>(1, root["next_id"].num(1)));
    for (const json::Value &pv : root["presets"].a) {
        Preset p;
        p.id = pv["id"].str();
        p.name = pv["name"].str();
        if (p.id.empty() || find(lib, p.id))
            continue;
        if (p.name.empty())
            p.name = p.id;
        patches_of(pv["items"], p.items);
        lib.presets.push_back(std::move(p));
    }
    const json::Value &profiles = root["profiles"];
    for (int i = 0; i < PROFILES; i++) {
        const json::Value &pv = profiles[kProfiles[i].layout];
        Profile &pr = lib.profiles[size_t(i)];
        for (const json::Value &lv : pv["layers"].a) {
            Layer l;
            l.preset = lv["preset"].str();
            l.on = lv["on"].type != json::Value::Bool || lv["on"].b;
            bool dup = false;
            for (const Layer &have : pr.layers)
                dup = dup || have.preset == l.preset;
            if (find(lib, l.preset) && !dup)
                pr.layers.push_back(l);
        }
        patches_of(pv["edits"], pr.edits);
        for (const json::Value &hv : pv["hidden"].a)
            if (hv.type == json::Value::Str && !hv.s.empty())
                lib.hidden[size_t(i)].insert(hv.s);
    }
    out = std::move(lib);
    return true;
}

// The HUD scene is 19.2 by 10.8 units with its origin at the frame centre and y up; it fills the frame.
inline constexpr float UNITS_W = 19.2f, UNITS_H = 10.8f;

struct Rect {
    float x0 = 0, y0 = 0, x1 = 0, y1 = 0;
    float w() const { return x1 - x0; }
    float h() const { return y1 - y0; }
    float cx() const { return (x0 + x1) * 0.5f; }
    float cy() const { return (y0 + y1) * 0.5f; }
    bool has(float x, float y) const { return x >= x0 && x < x1 && y >= y0 && y < y1; }
    bool valid() const { return x1 > x0 && y1 > y0; }
    Rect moved(float dx, float dy) const { return {x0 + dx, y0 + dy, x1 + dx, y1 + dy}; }
};

struct Canvas {
    float w = 1920, h = 1080;
    float px_per_ux() const { return w / UNITS_W; }
    float px_per_uy() const { return h / UNITS_H; }
    float to_ux(float dx_px) const { return dx_px / px_per_ux(); }
    float to_uy(float dy_px) const { return -dy_px / px_per_uy(); }
    Rect box(float min_x, float min_y, float max_x, float max_y) const
    {
        return {(min_x + UNITS_W / 2) * px_per_ux(), (UNITS_H / 2 - max_y) * px_per_uy(), (max_x + UNITS_W / 2) * px_per_ux(),
                (UNITS_H / 2 - min_y) * px_per_uy()};
    }
};

// The topmost box under (x, y): the smallest one, so an element inside a bigger one stays reachable.
inline int hit(const std::vector<Rect> &boxes, float x, float y)
{
    int best = -1;
    float area = 0;
    for (size_t i = 0; i < boxes.size(); i++) {
        const Rect &r = boxes[i];
        if (!r.valid() || !r.has(x, y))
            continue;
        float a = r.w() * r.h();
        if (best < 0 || a < area) {
            best = int(i);
            area = a;
        }
    }
    return best;
}

enum class Handle { none, tl, tr, bl, br };

inline Handle handle_at(const Rect &r, float x, float y, float size)
{
    auto near_pt = [&](float px, float py) { return std::fabs(x - px) <= size && std::fabs(y - py) <= size; };
    if (near_pt(r.x0, r.y0))
        return Handle::tl;
    if (near_pt(r.x1, r.y0))
        return Handle::tr;
    if (near_pt(r.x0, r.y1))
        return Handle::bl;
    if (near_pt(r.x1, r.y1))
        return Handle::br;
    return Handle::none;
}

// A corner drag's scale: the starting scale times how far the pointer is from the box centre against where the
// drag started, within the game's 0.5 to 2.
inline float drag_scale(float start_scale, const Rect &start_box, float sx, float sy, float x, float y)
{
    float d0 = std::hypot(sx - start_box.cx(), sy - start_box.cy());
    float d1 = std::hypot(x - start_box.cx(), y - start_box.cy());
    if (d0 < 1)
        return start_scale;
    return std::clamp(start_scale * d1 / d0, 0.5f, 2.0f);
}

struct Guide {
    bool vertical = true;
    float at = 0;
};

struct Snap {
    float dx = 0, dy = 0;
    std::vector<Guide> guides;
};

// Snaps a moving box's edges and centre to the frame's edges and centre lines and to the other boxes' edges and
// centres when one is within `threshold` pixels on that axis. Returns the correction and the guide lines to draw.
inline Snap snap(const Rect &moving, const std::vector<Rect> &others, const Canvas &c, float threshold)
{
    Snap s;
    std::vector<float> xs = {0, c.w * 0.5f, c.w}, ys = {0, c.h * 0.5f, c.h};
    for (const Rect &o : others) {
        if (!o.valid())
            continue;
        xs.insert(xs.end(), {o.x0, o.cx(), o.x1});
        ys.insert(ys.end(), {o.y0, o.cy(), o.y1});
    }
    auto best = [&](const std::vector<float> &targets, std::initializer_list<float> mine, float &delta, float &line) {
        float found = threshold + 1;
        for (float t : targets)
            for (float m : mine) {
                float d = t - m;
                if (std::fabs(d) < std::fabs(found)) {
                    found = d;
                    line = t;
                }
            }
        if (std::fabs(found) <= threshold) {
            delta = found;
            return true;
        }
        return false;
    };
    float lx = 0, ly = 0;
    if (best(xs, {moving.x0, moving.cx(), moving.x1}, s.dx, lx))
        s.guides.push_back({true, lx});
    if (best(ys, {moving.y0, moving.cy(), moving.y1}, s.dy, ly))
        s.guides.push_back({false, ly});
    return s;
}

// The TrueType font a game UIFont resource (art/fonts/*.font) carries: an sfnt header, after its byte length as a
// little-endian u32, whose table directory fits in what follows. Empty when there is none.
inline std::string embedded_ttf(std::string_view font)
{
    auto be16 = [&](size_t at) { return uint32_t(uint8_t(font[at])) << 8 | uint8_t(font[at + 1]); };
    auto be32 = [&](size_t at) { return be16(at) << 16 | be16(at + 2); };
    for (size_t at = 4; at + 12 <= font.size(); at++) {
        if (font[at] != 0 || font[at + 1] != 1 || font[at + 2] != 0 || font[at + 3] != 0)
            continue;
        uint32_t tables = be16(at + 4);
        if (tables < 4 || tables > 64 || at + 12 + size_t(tables) * 16 > font.size())
            continue;
        uint32_t len = uint32_t(uint8_t(font[at - 4])) | uint32_t(uint8_t(font[at - 3])) << 8 |
                       uint32_t(uint8_t(font[at - 2])) << 16 | uint32_t(uint8_t(font[at - 1])) << 24;
        if (len < 12 + tables * 16 || len > font.size() - at)
            continue;
        bool fits = true;
        for (uint32_t t = 0; t < tables && fits; t++) {
            uint32_t off = be32(at + 12 + t * 16 + 8), size = be32(at + 12 + t * 16 + 12);
            fits = off <= len && size <= len - off;
        }
        if (fits)
            return std::string(font.substr(at, len));
    }
    return {};
}

// The rows a scrolling list shows: the first row and how many, for a list of `n` rows of `row` pixels in `height`.
inline void visible_rows(size_t n, float row, float height, float scroll, size_t &first, size_t &count)
{
    if (row <= 0 || n == 0) {
        first = count = 0;
        return;
    }
    float max_scroll = std::max(0.0f, float(n) * row - height);
    scroll = std::clamp(scroll, 0.0f, max_scroll);
    first = size_t(scroll / row);
    count = std::min(n - first, size_t(std::ceil(height / row)) + 1);
}

}
