#pragma once

#include <array>
#include <set>
#include <string>

#include "core/apply/content/uidb.hpp"
#include "core/hud/osd_editor_logic.hpp"

// Which HUD components each session layout holds, from the game's hud_layouts.uidl as the build left it: the
// `default` layout's components are in every session, each session layout adds its own, and a session entry whose
// template is `excluded` takes a default one out of that session. A component is named by its dynamicKey, the name
// in the element keys (djb2(layout + key)) and in lng_hud_component_<key>.
namespace hud::osd {

inline constexpr const char *LAYOUTS_URI = "eaid://ui_package/art/osd/screens/hud_layouts/hud_layouts.uidl";
inline constexpr const char *EXCLUDED_TEMPLATE = "excluded";

struct SessionComponents {
    bool known = false;
    std::array<std::set<std::string>, PROFILES> of;

    bool has(int profile, const std::string &comp) const
    {
        return !known || profile < 0 || profile >= PROFILES || of[size_t(profile)].count(comp) != 0;
    }
};

inline SessionComponents session_components(const std::string &bytes, std::string &why)
{
    namespace uidb = swofty_core::apply::content::uidb;
    SessionComponents out;
    uidb::Pkg pkg;
    if (!pkg.read(bytes)) {
        why = pkg.why;
        return out;
    }
    auto child = [](const uidb::Node &n, const char *key) -> const uidb::Node * {
        for (const auto &it : n.items)
            if (it.first.value == key)
                return &it.second;
        return nullptr;
    };
    const uidb::Node *layouts = child(pkg.root, "layouts");
    if (!layouts || layouts->kind != uidb::Node::array) {
        why = "hud_layouts has no layouts list";
        return out;
    }
    std::set<std::string> shared;
    std::array<std::set<std::string>, PROFILES> added, removed;
    bool have_default = false;
    for (const uidb::Node &l : layouts->list) {
        if (l.kind != uidb::Node::object)
            continue;
        std::string id = uidb::Pkg::text_of(l, "id");
        int p = profile_of(id);
        if (id != "default" && p < 0)
            continue;
        const uidb::Node *comps = child(l, "components");
        if (!comps || comps->kind != uidb::Node::array)
            continue;
        for (const uidb::Node &c : comps->list) {
            if (c.kind != uidb::Node::object)
                continue;
            std::string key = uidb::Pkg::text_of(c, "eDynamicLayout.dynamicKey");
            if (key.empty())
                key = uidb::Pkg::text_of(c, "nameId");
            if (key.empty())
                continue;
            bool excluded = uidb::Pkg::text_of(c, "eDynamicLayout.dynamicTemplate") == EXCLUDED_TEMPLATE;
            if (id == "default") {
                if (!excluded)
                    shared.insert(key);
            } else {
                (excluded ? removed : added)[size_t(p)].insert(key);
            }
        }
        have_default = have_default || id == "default";
    }
    if (!have_default) {
        why = "hud_layouts has no default layout";
        return out;
    }
    for (int p = 0; p < PROFILES; p++) {
        std::set<std::string> &s = out.of[size_t(p)];
        s = shared;
        s.insert(added[size_t(p)].begin(), added[size_t(p)].end());
        for (const std::string &k : removed[size_t(p)])
            if (!added[size_t(p)].count(k))
                s.erase(k);
    }
    out.known = true;
    return out;
}

}
