// SPDX-License-Identifier: MIT
#pragma once
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <string>
#include <string_view>
#include <vector>

#include <swofty/mfd.hpp>

// A fake core for host tests of an addon with MFD rows: it installs a SwoftyApi whose hooks table runs the handlers
// attached to hud.mfd.row, and an MFD table over the rows the test adds. One fake is installed at a time; it restores
// the previous swofty::api when it goes away.
//
//   swofty::fake::Mfd fake;
//   fake.row("engine_map", {"1 QUALI", "2 PUSH", "3 STANDARD"}, 2);
//   fake.row("traffic", {"LOW", "MEDIUM", "HIGH"}, 0, true);
//   fake.install();
//   my_addon_subscribe();                       // swofty::events::on<hud::mfd::events::Row>().after(...)
//   fake.press("engine_map", false);            // the player's left: 2 -> 1, fires hud.mfd.row
//   my_addon_sets_traffic();                    // hud::mfd::set_value("traffic", 2), set_tone(...)
//   fake.value("traffic"); fake.tone("traffic"); fake.shown("traffic");
//   fake.pit_label(); fake.pit_value(); fake.pit_tone();   // the last set_pit_info
//
// The rows belong to the addon the fake names (addon(), "fake.addon" unless set_addon changes it); every call the
// addon makes reaches them, as the core does for the calling addon's own rows.

namespace swofty::fake {

class Mfd {
public:
    struct Row {
        std::string id;
        std::vector<std::string> values;
        uint32_t value = 0;
        bool read_only = false;
        std::string text;
        hud::mfd::Tone tone = hud::mfd::Tone::white;
    };

    Mfd()
    {
        hooks_ = SwoftyHooks{};
        hooks_.version = SWOFTY_HOOKS_VERSION;
        hooks_.available = &h_available;
        hooks_.live = &h_live;
        hooks_.attach = &h_attach;
        hooks_.detach = &h_detach;
        hooks_.attach_in = &h_attach_in;
        hooks_.fire = &h_fire;
        table_ = SwoftyMfd{};
        table_.size = sizeof table_;
        table_.version = SWOFTY_MFD_VERSION;
        table_.value = &t_value;
        table_.set_value = &t_set_value;
        table_.set_text = &t_set_text;
        table_.set_tone = &t_set_tone;
        table_.set_pit_info = &t_set_pit_info;
        api_ = SwoftyApi{};
        api_.version = 9;
        api_.log = &f_log;
        api_.hooks = &hooks_;
    }

    ~Mfd() { uninstall(); }
    Mfd(const Mfd &) = delete;
    Mfd &operator=(const Mfd &) = delete;

    void install()
    {
        if (current() == this)
            return;
        previous_ = swofty::api;
        current() = this;
        swofty::api = &api_;
        if (table_on_)
            hud::mfd::detail::set_table(&table_);
    }

    void uninstall()
    {
        if (current() != this)
            return;
        current() = nullptr;
        swofty::api = previous_;
        hud::mfd::detail::set_table(nullptr);
    }

    void set_table_present(bool on)
    {
        table_on_ = on;
        if (current() == this)
            hud::mfd::detail::set_table(on ? &table_ : nullptr);
    }

    void set_addon(std::string_view id) { addon_ = id; }
    const std::string &addon() const { return addon_; }

    void row(std::string_view id, std::vector<std::string> values, uint32_t value = 0, bool read_only = false)
    {
        rows_.push_back({std::string(id), std::move(values), value, read_only, {}, hud::mfd::Tone::white});
    }

    // The player's left (right false) or right on the row, as the MFD steps it: one value at a time, stopping at the
    // ends; a one-value row is pressed. Fires hud.mfd.row when the value moved or the row was pressed. False for a
    // read-only or unknown row.
    bool press(std::string_view id, bool right)
    {
        Row *r = find(id);
        if (!r || r->read_only || r->values.empty())
            return false;
        hud::mfd::events::Row e{};
        e.old_index = e.new_index = r->value;
        e.right = right ? 1 : 0;
        if (r->values.size() == 1) {
            e.pressed = 1;
        } else {
            uint32_t last = uint32_t(r->values.size() - 1);
            uint32_t next = right ? (r->value < last ? r->value + 1 : last) : (r->value > 0 ? r->value - 1 : 0);
            if (next == r->value)
                return true;
            r->value = e.new_index = next;
            r->text.clear();
        }
        std::snprintf(e.addon, sizeof e.addon, "%s", addon_.c_str());
        std::snprintf(e.row, sizeof e.row, "%.*s", int(id.size()), id.data());
        fire(e);
        return true;
    }

    std::optional<uint32_t> value(std::string_view id) const
    {
        const Row *r = find(id);
        return r ? std::optional<uint32_t>(r->value) : std::nullopt;
    }

    hud::mfd::Tone tone(std::string_view id) const
    {
        const Row *r = find(id);
        return r ? r->tone : hud::mfd::Tone::white;
    }

    // What the row shows: the addon's set_text text, else its value's text.
    std::string shown(std::string_view id) const
    {
        const Row *r = find(id);
        if (!r)
            return {};
        if (!r->text.empty())
            return r->text;
        return r->value < r->values.size() ? r->values[r->value] : std::string();
    }

    size_t handlers() const { return handlers_.size(); }

    // Whether the addon declares hud.pit_info (true unless a test turns it off), and the line it last set.
    void set_pit_info_declared(bool on) { pit_declared_ = on; }
    const std::string &pit_label() const { return pit_label_; }
    const std::string &pit_value() const { return pit_value_; }
    hud::mfd::Tone pit_tone() const { return pit_tone_; }
    bool pit_shown() const { return !pit_label_.empty(); }

private:
    struct Handler {
        uint32_t phase;
        SwoftyHookFn fn;
        void *user;
        uint32_t token;
    };

    static Mfd *&current()
    {
        static Mfd *c = nullptr;
        return c;
    }

    Row *find(std::string_view id)
    {
        for (auto &r : rows_)
            if (r.id == id)
                return &r;
        return nullptr;
    }

    const Row *find(std::string_view id) const { return const_cast<Mfd *>(this)->find(id); }

    void fire(hud::mfd::events::Row &payload)
    {
        payload.size = uint32_t(sizeof payload);
        payload.payload_version = hud::mfd::events::Row::version;
        std::vector<Handler> hs = handlers_;
        for (uint32_t phase : {uint32_t(SWOFTY_PHASE_BEFORE), uint32_t(SWOFTY_PHASE_AFTER)})
            for (auto &h : hs)
                if (h.phase == phase) {
                    SwoftyHookCall call{};
                    call.size = sizeof call;
                    call.phase = phase;
                    call.point = hud::mfd::events::Row::point;
                    call.payload = &payload;
                    h.fn(h.user, &call);
                }
    }

    static bool row_point(const char *point) { return point && !std::strcmp(point, hud::mfd::events::Row::point); }

    static void f_log(const char *fmt, ...)
    {
        va_list a;
        va_start(a, fmt);
        std::vfprintf(stderr, fmt, a);
        va_end(a);
        std::fputc('\n', stderr);
    }

    static int h_available() { return current() ? 1 : 0; }

    static int h_live(const char *point, uint32_t *version)
    {
        if (!current() || !row_point(point))
            return SWOFTY_ASSET_UNAVAILABLE;
        if (version)
            *version = hud::mfd::events::Row::version;
        return SWOFTY_ASSET_OK;
    }

    static int h_attach(const char *point, uint32_t phase, int32_t, SwoftyHookFn fn, void *user, uint32_t *token)
    {
        Mfd *c = current();
        if (!c || !fn || !row_point(point))
            return SWOFTY_ASSET_INVALID;
        uint32_t t = ++c->next_token_;
        c->handlers_.push_back({phase, fn, user, t});
        if (token)
            *token = t;
        return SWOFTY_ASSET_OK;
    }

    static int h_attach_in(const char *point, uint32_t phase, int32_t priority, SwoftyText, SwoftyHookFn fn, void *user,
                           uint32_t *token)
    {
        return h_attach(point, phase, priority, fn, user, token);
    }

    static int h_detach(uint32_t token)
    {
        Mfd *c = current();
        if (!c)
            return SWOFTY_ASSET_INVALID;
        for (auto it = c->handlers_.begin(); it != c->handlers_.end(); ++it)
            if (it->token == token) {
                c->handlers_.erase(it);
                return SWOFTY_ASSET_OK;
            }
        return SWOFTY_ASSET_INVALID;
    }

    static int h_fire(const char *, void *, int *replaced)
    {
        if (replaced)
            *replaced = 0;
        return SWOFTY_ASSET_OK;
    }

    static Row *table_row(const char *id)
    {
        Mfd *c = current();
        return c && id ? c->find(id) : nullptr;
    }

    static int t_value(const char *id, uint32_t *index)
    {
        Row *r = table_row(id);
        if (!r)
            return SWOFTY_MFD_NO_ROW;
        if (index)
            *index = r->value;
        return SWOFTY_MFD_OK;
    }

    static int t_set_value(const char *id, uint32_t index)
    {
        Row *r = table_row(id);
        if (!r)
            return SWOFTY_MFD_NO_ROW;
        if (index >= r->values.size())
            return SWOFTY_MFD_BAD_VALUE;
        r->value = index;
        r->text.clear();
        return SWOFTY_MFD_OK;
    }

    static int t_set_text(const char *id, const char *text)
    {
        Row *r = table_row(id);
        if (!r)
            return SWOFTY_MFD_NO_ROW;
        if (!text || std::strlen(text) > hud::mfd::TEXT_BYTES)
            return SWOFTY_MFD_BAD_VALUE;
        for (const char *p = text; *p; p++)
            if (static_cast<unsigned char>(*p) < 0x20 || *p == 0x7f)
                return SWOFTY_MFD_BAD_VALUE;
        r->text = text;
        return SWOFTY_MFD_OK;
    }

    static int t_set_tone(const char *id, uint32_t tone)
    {
        Row *r = table_row(id);
        if (!r)
            return SWOFTY_MFD_NO_ROW;
        if (tone > SWOFTY_MFD_TONE_RED)
            return SWOFTY_MFD_BAD_VALUE;
        r->tone = hud::mfd::Tone(tone);
        return SWOFTY_MFD_OK;
    }

    static bool printable(const char *text, size_t max)
    {
        if (!text || std::strlen(text) > max)
            return false;
        for (const char *p = text; *p; p++)
            if (static_cast<unsigned char>(*p) < 0x20 || *p == 0x7f)
                return false;
        return true;
    }

    static int t_set_pit_info(const char *label, const char *value, uint32_t tone)
    {
        Mfd *c = current();
        if (!c || !c->pit_declared_)
            return SWOFTY_MFD_NO_ROW;
        if (!printable(label, hud::mfd::LABEL_BYTES) || !printable(value, hud::mfd::TEXT_BYTES) || tone > SWOFTY_MFD_TONE_RED)
            return SWOFTY_MFD_BAD_VALUE;
        c->pit_label_ = label;
        c->pit_value_ = *label ? value : "";
        c->pit_tone_ = hud::mfd::Tone(tone);
        return SWOFTY_MFD_OK;
    }

    SwoftyApi api_{};
    SwoftyHooks hooks_{};
    SwoftyMfd table_{};
    const SwoftyApi *previous_ = nullptr;
    std::vector<Handler> handlers_;
    std::vector<Row> rows_;
    std::string addon_ = "fake.addon";
    std::string pit_label_, pit_value_;
    hud::mfd::Tone pit_tone_ = hud::mfd::Tone::white;
    bool pit_declared_ = true;
    uint32_t next_token_ = 0;
    bool table_on_ = true;
};

}
