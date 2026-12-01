// SPDX-License-Identifier: MIT
#pragma once
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <string_view>
#include <vector>

#include <swofty/systems/radio.hpp>

// A fake core for host tests of an addon that posts or follows radio lines: it installs a SwoftyApi whose hooks table
// runs the handlers attached to radio.line, radio.line.start and radio.line.end, and a radio table that records what
// the addon posts. One fake is installed at a time; it restores the previous swofty::api when it goes away.
//
//   swofty::fake::Radio fake;
//   fake.install();
//   my_addon_subscribe();                                   // swofty::events::on<radio::events::Line>().after(...)
//   uint32_t id = fake.line(3, radio::Role::driver, "Box, box.");   // radio.line
//   fake.start(id);                                         // radio.line.start
//   fake.end(id);                                           // radio.line.end, reason finished
//
// As a producer, the addon calls swofty::radio::post and the fake answers ok, keeps the message in posted() (clips,
// gain and transcript included) and numbers it like the core does; set_result makes post answer a refusal instead, and
// set_version(1) plays a core without clips, gain and transcripts.

namespace swofty::fake {

class Radio {
public:
    Radio()
    {
        hooks_ = SwoftyHooks{};
        hooks_.version = SWOFTY_HOOKS_VERSION;
        hooks_.available = &h_available;
        hooks_.live = &h_live;
        hooks_.attach = &h_attach;
        hooks_.detach = &h_detach;
        hooks_.attach_in = &h_attach_in;
        hooks_.fire = &h_fire;
        table_ = SwoftyRadio{};
        table_.size = sizeof table_;
        table_.version = SWOFTY_RADIO_VERSION;
        table_.post = &t_post;
        table_.cancel = &t_cancel;
        table_.pending = &t_pending;
        api_ = SwoftyApi{};
        api_.version = 9;
        api_.log = &f_log;
        api_.hooks = &hooks_;
    }

    ~Radio() { uninstall(); }
    Radio(const Radio &) = delete;
    Radio &operator=(const Radio &) = delete;

    void install()
    {
        if (current() == this)
            return;
        previous_ = swofty::api;
        current() = this;
        swofty::api = &api_;
        if (table_on_)
            radio::detail::set_table(&table_);
    }

    void uninstall()
    {
        if (current() != this)
            return;
        current() = nullptr;
        swofty::api = previous_;
        radio::detail::set_table(nullptr);
    }

    void set_live(bool on) { live_ = on; }

    void set_table_present(bool on)
    {
        table_on_ = on;
        if (current() == this)
            radio::detail::set_table(on ? &table_ : nullptr);
    }

    void set_result(radio::Result r) { result_ = r; }

    void set_version(uint32_t v) { table_.version = v; }

    size_t handlers(std::string_view point) const
    {
        size_t n = 0;
        for (auto &h : handlers_)
            n += h.point == point;
        return n;
    }

    const std::vector<radio::Message> &posted() const { return posted_; }
    const std::vector<uint32_t> &cancelled() const { return cancelled_; }

    uint32_t line(uint8_t vehicle, radio::Role role, std::string_view text, radio::Category category = radio::Category::other,
                  uint32_t duration_ms = 3000, std::string_view driver = {}, bool audio = false, bool transcript = false)
    {
        uint32_t id = radio::ID_BIT | ++next_id_;
        radio::events::Line p{};
        p.id = id;
        p.duration_ms = duration_ms;
        p.vehicle = vehicle;
        p.role = role;
        p.category = category;
        p.has_audio = audio ? 1 : 0;
        p.flags = transcript ? radio::FLAG_TRANSCRIPT : 0;
        p.reason = radio::End::finished;
        std::snprintf(p.addon, sizeof p.addon, "fake.addon");
        std::snprintf(p.driver, sizeof p.driver, "%.*s", int(driver.size()), driver.data());
        std::snprintf(p.text, sizeof p.text, "%.*s", int(text.size()), text.data());
        lines_[id] = p;
        fire(p);
        return id;
    }

    bool start(uint32_t id)
    {
        auto it = lines_.find(id);
        if (it == lines_.end())
            return false;
        radio::events::Started p;
        static_cast<radio::events::Line &>(p) = it->second;
        fire(p);
        return true;
    }

    bool end(uint32_t id, radio::End reason = radio::End::finished, uint32_t played_ms = 0)
    {
        auto it = lines_.find(id);
        if (it == lines_.end())
            return false;
        radio::events::Ended p;
        static_cast<radio::events::Line &>(p) = it->second;
        p.reason = reason;
        p.played_ms = played_ms ? played_ms : p.duration_ms;
        lines_.erase(it);
        fire(p);
        return true;
    }

private:
    struct Handler {
        std::string point;
        uint32_t phase;
        SwoftyHookFn fn;
        void *user;
        uint32_t token;
    };

    static Radio *&current()
    {
        static Radio *c = nullptr;
        return c;
    }

    template <class E> void fire(E &payload)
    {
        payload.size = uint32_t(sizeof(E));
        payload.payload_version = E::version;
        std::vector<Handler> hs = handlers_;
        for (uint32_t phase : {uint32_t(SWOFTY_PHASE_BEFORE), uint32_t(SWOFTY_PHASE_AFTER)})
            for (auto &h : hs)
                if (h.point == E::point && h.phase == phase) {
                    SwoftyHookCall call{};
                    call.size = sizeof call;
                    call.phase = phase;
                    call.point = E::point;
                    call.payload = &payload;
                    h.fn(h.user, &call);
                }
    }

    static bool radio_point(const char *point)
    {
        return point && (!std::strcmp(point, radio::events::Line::point) || !std::strcmp(point, radio::events::Started::point) ||
                         !std::strcmp(point, radio::events::Ended::point));
    }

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
        Radio *c = current();
        if (!c || !radio_point(point) || !c->live_)
            return SWOFTY_ASSET_UNAVAILABLE;
        if (version)
            *version = radio::events::Line::version;
        return SWOFTY_ASSET_OK;
    }

    static int h_attach(const char *point, uint32_t phase, int32_t, SwoftyHookFn fn, void *user, uint32_t *token)
    {
        Radio *c = current();
        if (!c || !point || !fn)
            return SWOFTY_ASSET_INVALID;
        uint32_t t = ++c->next_token_;
        c->handlers_.push_back({point, phase, fn, user, t});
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
        Radio *c = current();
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

    static int t_post(const SwoftyRadioLine *line, uint32_t *id)
    {
        Radio *c = current();
        if (!c || !line || !line->text)
            return SWOFTY_RADIO_BAD_TEXT;
        if (c->result_ != radio::Result::ok)
            return int(c->result_);
        radio::Message m;
        m.text = line->text;
        m.vehicle = line->vehicle;
        m.driver = line->driver ? line->driver : "";
        m.role = radio::Role(line->role);
        m.category = radio::Category(line->category);
        m.duration_ms = line->duration_ms;
        m.audio = line->audio ? line->audio : "";
        if (c->table_.version >= 2 && line->size >= offsetof(SwoftyRadioLine, flags) + sizeof line->flags) {
            for (uint32_t i = 0; line->clips && i < line->clip_count; i++)
                m.clips.push_back(line->clips[i] ? line->clips[i] : "");
            m.gain = line->gain;
            m.transcript = (line->flags & SWOFTY_RADIO_TRANSCRIPT) != 0;
        }
        c->posted_.push_back(std::move(m));
        if (id)
            *id = radio::ID_BIT | ++c->next_id_;
        return SWOFTY_RADIO_OK;
    }

    static int t_cancel(uint32_t id)
    {
        Radio *c = current();
        if (!c)
            return SWOFTY_RADIO_OFF;
        c->cancelled_.push_back(id);
        return SWOFTY_RADIO_OK;
    }

    static uint32_t t_pending()
    {
        Radio *c = current();
        return c ? uint32_t(c->posted_.size() - c->cancelled_.size()) : 0;
    }

    SwoftyApi api_{};
    SwoftyHooks hooks_{};
    SwoftyRadio table_{};
    const SwoftyApi *previous_ = nullptr;
    std::vector<Handler> handlers_;
    std::map<uint32_t, radio::events::Line> lines_;
    std::vector<radio::Message> posted_;
    std::vector<uint32_t> cancelled_;
    radio::Result result_ = radio::Result::ok;
    uint32_t next_token_ = 0, next_id_ = 0;
    bool live_ = true, table_on_ = true;
};

}
