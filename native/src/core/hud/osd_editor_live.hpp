#pragma once

#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

#include "core/hud/slots_logic.hpp"

// The live HUD under the HUD editor. In a session the editor previews the HUD screen the game built for that session
// (HudScreenViewModel::onScreenActivated builds its dynamic layout from hud_layouts/<session>/default), so the game's
// own layout switch moves the selection boxes and not the art. The editor rebuilds that dynamic layout for the tab it
// shows, with the same game function and the same path the HUD screen uses, and builds the session's own path again
// when it closes.
namespace hud::osd {

inline constexpr const char *LIVE_ROOT = "hud_layouts";
inline constexpr const char *LIVE_DEFAULT = "default";
inline constexpr uintptr_t LIVE_DYNAMIC = 0x440, LIVE_CTX = 0x740, LIVE_INDEX_NODE = 0x3f0, LIVE_DATA = 0x290;
inline constexpr uintptr_t PATH_ROOT = 0x0, PATH_PARTS = 0x10, PATH_COUNT = 0x30, PATH_SIZE = 0x38;
inline constexpr size_t PATH_MAX_PARTS = 4;
inline constexpr uintptr_t STR_CHARS = 9;

struct LivePath {
    std::string root;
    std::vector<std::string> parts;

    std::string layout() const { return parts.size() > 1 ? parts.front() : std::string(); }
    std::string text() const
    {
        std::string out = root;
        for (const std::string &p : parts)
            out += "/" + p;
        return out;
    }
    bool operator==(const LivePath &o) const { return root == o.root && parts == o.parts; }
};

inline LivePath live_path(const std::string &root, const std::string &layout)
{
    LivePath p;
    p.root = root.empty() ? LIVE_ROOT : root;
    if (!layout.empty())
        p.parts.push_back(layout);
    p.parts.push_back(LIVE_DEFAULT);
    return p;
}

struct LiveHud {
    uintptr_t dynamic = 0, ctx = 0, dynamic_vt = 0, screen_vt = 0;
    uint64_t serial = 0;
    LivePath session, shown;

    uintptr_t screen() const { return dynamic ? dynamic - LIVE_DYNAMIC : 0; }
    bool known() const { return dynamic && !session.parts.empty(); }
};

inline bool is_live_hud(uintptr_t dynamic, uintptr_t ctx, bool attach_only)
{
    return !attach_only && dynamic > LIVE_DYNAMIC && ctx == dynamic - LIVE_DYNAMIC + LIVE_CTX;
}

inline bool steer(const LiveHud &h, bool open, const std::string &editor_layout, LivePath &want)
{
    if (!h.known())
        return false;
    want = open && !editor_layout.empty() ? live_path(h.session.root, editor_layout) : h.session;
    return !(want == h.shown);
}

// Starting the rebuilt elements. Each child of the dynamic layout is a view model the build creates bound to the HUD
// screen's binding manager. The game starts a view model with binding message 0x4d kind 0, which sets its active flag
// and calls its onScreenActivated slot (the dial builds its panel and follows the current car there). The HUD screen
// sends that to the children it builds on activation; a child built later, as the editor's rebuild is, stays bound and
// idle, so the editor sends kind 0 itself to the bound, idle children of a session's own layout.
inline constexpr uintptr_t VM_ID = 0x250, VM_FLAGS = 0x25c;
inline constexpr uintptr_t DYN_CHILDREN = 0x288, DYN_CHILDREN_END = 0x290, DYN_MGR = 0x28, MGR_LIVE = 0x38;
inline constexpr uint8_t VM_BOUND = 0x4, VM_ACTIVE = 0x10;
inline constexpr uint32_t MSG_BINDING = 0x4d, EV_START = 0;
inline constexpr size_t MAX_CHILDREN = 256;
inline constexpr uintptr_t BROADCAST_LEA = 0x21, BROADCAST_LEA_END = 0x28;

struct BindingMsg {
    uintptr_t vtable = 0;
    uint64_t spare = 0;
    uint32_t type = MSG_BINDING, id = 0, id2 = 0, pad = 0;
    uint32_t kind = EV_START, pad2 = 0;
    uint64_t tail[3] = {};
};
static_assert(offsetof(BindingMsg, type) == 0x10 && offsetof(BindingMsg, id) == 0x14 && offsetof(BindingMsg, id2) == 0x18 &&
              offsetof(BindingMsg, kind) == 0x20);

struct Child {
    uintptr_t vm = 0;
    uint32_t id = 0;
    uint8_t flags = 0;
};

struct Starts {
    std::vector<uint32_t> ids;
    size_t children = 0, running = 0, idle = 0, unbound = 0;

    bool settled() const { return idle == 0 && unbound == 0; }
};

inline Starts plan_starts(const std::vector<Child> &kids, uint8_t screen_flags, bool mgr_live)
{
    Starts s;
    s.children = kids.size();
    bool can = mgr_live && (screen_flags & VM_ACTIVE);
    for (const Child &k : kids) {
        if (k.flags & VM_ACTIVE)
            s.running++;
        else if (!(k.flags & VM_BOUND) || !k.id)
            s.unbound++;
        else {
            s.idle++;
            if (can)
                s.ids.push_back(k.id);
        }
    }
    return s;
}

template <class Mem> std::string game_text(const slots::Reader<Mem> &r, uintptr_t s)
{
    std::string out;
    if (!s)
        return out;
    for (size_t n = 0; n < 127; n++) {
        char c = 0;
        if (!r.get(s + STR_CHARS + n, c) || !c)
            break;
        out += c;
    }
    return out;
}

template <class Mem> bool read_children(const slots::Reader<Mem> &r, uintptr_t dynamic, std::vector<Child> &out)
{
    out.clear();
    uintptr_t b = r.ptr(dynamic + DYN_CHILDREN), e = r.ptr(dynamic + DYN_CHILDREN_END);
    if (!dynamic || (!b && !e))
        return true;
    if (!b || e < b || (e - b) % 8 || (e - b) / 8 > MAX_CHILDREN)
        return false;
    for (uintptr_t at = b; at < e; at += 8) {
        Child c;
        c.vm = r.ptr(at);
        if (!c.vm)
            continue;
        if (!r.get(c.vm + VM_ID, c.id) || !r.get(c.vm + VM_FLAGS, c.flags))
            return false;
        out.push_back(c);
    }
    return true;
}

template <class Mem> bool read_path(const slots::Reader<Mem> &r, uintptr_t path, LivePath &out)
{
    uint64_t count = 0;
    if (!path || !r.get(path + PATH_COUNT, count) || count == 0 || count > PATH_MAX_PARTS)
        return false;
    LivePath p;
    p.root = game_text(r, r.ptr(path + PATH_ROOT));
    for (uint64_t i = 0; i < count; i++) {
        std::string part = game_text(r, r.ptr(path + PATH_PARTS + i * 8));
        if (part.empty())
            return false;
        p.parts.push_back(part);
    }
    out = p;
    return true;
}

}
