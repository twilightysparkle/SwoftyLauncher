// SPDX-License-Identifier: MIT
#pragma once
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include <swofty/systems/voice.hpp>

// A fake core for host tests of an addon that uses the voice commands: it installs a SwoftyApi whose hooks table runs
// the handlers attached to voice.listen and voice.command, and a voice table that keeps what the addon registers, adds,
// hears and runs. One fake is installed at a time; it restores the previous swofty::api when it goes away.
//
//   swofty::fake::Voice fake;
//   fake.install();
//   fake.game_commands({{"Box", "box this lap"}, {"Engineer Quiet", "engineer quiet"}});   // the active list
//   my_addon_on_load();                                    // voice::recognise, voice::add, events::on<...>()
//   fake.listen(true);                                     // the recogniser's listen(user, 1), then voice.listen
//   bool handled = fake.command("can we undercut him");    // voice.command, as the core fires it for other text
//   swofty::voice::run("Box");                             // fake.ran() holds "Box"
//
// run takes a game command by its name or its phrase (letter case and punctuation aside) and keeps its name in ran();
// a command the active list does not hold, or any command after set_recognition(false), answers not_active.

namespace swofty::fake {

class Voice {
public:
    struct GameCommand {
        std::string name, phrase;
    };

    Voice()
    {
        hooks_ = SwoftyHooks{};
        hooks_.version = SWOFTY_HOOKS_VERSION;
        hooks_.available = &h_available;
        hooks_.live = &h_live;
        hooks_.attach = &h_attach;
        hooks_.detach = &h_detach;
        hooks_.attach_in = &h_attach_in;
        hooks_.fire = &h_fire;
        table_ = SwoftyVoice{};
        table_.size = sizeof table_;
        table_.version = SWOFTY_VOICE_VERSION;
        table_.recognise = &t_recognise;
        table_.heard = &t_heard;
        table_.commands = &t_commands;
        table_.add = &t_add;
        table_.state = &t_state;
        table_.run = &t_run;
        api_ = SwoftyApi{};
        api_.version = 9;
        api_.log = &f_log;
        api_.hooks = &hooks_;
    }

    ~Voice() { uninstall(); }
    Voice(const Voice &) = delete;
    Voice &operator=(const Voice &) = delete;

    void install()
    {
        if (current() == this)
            return;
        previous_ = swofty::api;
        current() = this;
        swofty::api = &api_;
        voice::detail::set_table(&table_);
    }

    void uninstall()
    {
        if (current() != this)
            return;
        current() = nullptr;
        swofty::api = previous_;
        voice::detail::set_table(nullptr);
    }

    void game_commands(std::vector<GameCommand> list) { game_ = std::move(list); }
    void set_recognition(bool on) { recognition_ = on; }
    void set_live(bool on) { live_ = on; }

    bool recogniser() const { return listen_ != nullptr; }
    const std::vector<std::string> &ran() const { return ran_; }
    const std::vector<std::pair<std::string, float>> &heard() const { return heard_; }
    const std::vector<std::string> &added() const { return added_; }

    size_t handlers(std::string_view point) const
    {
        size_t n = 0;
        for (auto &h : handlers_)
            n += h.point == point;
        return n;
    }

    void listen(bool on)
    {
        listening_ = on;
        if (listen_)
            listen_(user_, on ? 1 : 0);
        voice::events::Listen p{};
        p.on = on ? 1 : 0;
        fire(p);
    }

    // Fires voice.command for text that is no game command; true when a replace handler handled it.
    bool command(std::string_view text, float confidence = 1.0f)
    {
        voice::events::Command p{};
        p.confidence = confidence;
        std::string k = key(text);
        for (size_t i = 0; i < added_.size(); i++)
            if (key(added_[i]) == k) {
                p.id = voice::ID_BIT | uint32_t(i + 1);
                std::snprintf(p.addon, sizeof p.addon, "fake.addon");
                break;
            }
        std::snprintf(p.text, sizeof p.text, "%.*s", int(text.size()), text.data());
        return fire(p);
    }

private:
    struct Handler {
        std::string point;
        uint32_t phase;
        SwoftyHookFn fn;
        void *user;
        uint32_t token;
    };

    static Voice *&current()
    {
        static Voice *c = nullptr;
        return c;
    }

    static std::string key(std::string_view s)
    {
        std::string out;
        bool gap = false;
        for (char c : s) {
            unsigned char u = uint8_t(c);
            bool word = u >= 0x80 || (u >= '0' && u <= '9') || (u >= 'a' && u <= 'z') || (u >= 'A' && u <= 'Z') || u == '\'';
            if (!word) {
                gap = !out.empty();
                continue;
            }
            if (gap)
                out += ' ';
            gap = false;
            out += char(u >= 'A' && u <= 'Z' ? u + 32 : u);
        }
        return out;
    }

    template <class E> bool fire(E &payload)
    {
        payload.size = uint32_t(sizeof(E));
        payload.payload_version = E::version;
        std::vector<Handler> hs = handlers_;
        int replaced = 0;
        for (uint32_t phase : {uint32_t(SWOFTY_PHASE_BEFORE), uint32_t(SWOFTY_PHASE_REPLACE), uint32_t(SWOFTY_PHASE_AFTER)})
            for (auto &h : hs) {
                if (h.point != E::point || h.phase != phase || (phase == SWOFTY_PHASE_REPLACE && replaced))
                    continue;
                SwoftyHookCall call{};
                call.size = sizeof call;
                call.phase = phase;
                call.point = E::point;
                call.payload = &payload;
                call.replaced = replaced;
                int r = h.fn(h.user, &call);
                if (phase == SWOFTY_PHASE_REPLACE && r)
                    replaced = 1;
            }
        return replaced != 0;
    }

    static bool voice_point(const char *point)
    {
        return point && (!std::strcmp(point, voice::events::Listen::point) || !std::strcmp(point, voice::events::Command::point));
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
        Voice *c = current();
        if (!c || !voice_point(point) || !c->live_)
            return SWOFTY_ASSET_UNAVAILABLE;
        if (version)
            *version = voice::events::Command::version;
        return SWOFTY_ASSET_OK;
    }

    static int h_attach(const char *point, uint32_t phase, int32_t, SwoftyHookFn fn, void *user, uint32_t *token)
    {
        Voice *c = current();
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
        Voice *c = current();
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

    static int t_recognise(const SwoftyVoiceRecogniser *r)
    {
        Voice *c = current();
        if (!c)
            return SWOFTY_VOICE_OFF;
        c->listen_ = r && r->size >= sizeof(SwoftyVoiceRecogniser) ? r->listen : nullptr;
        c->user_ = c->listen_ ? r->user : nullptr;
        return SWOFTY_VOICE_OK;
    }

    static int t_heard(const char *text, float confidence)
    {
        Voice *c = current();
        if (!c)
            return SWOFTY_VOICE_OFF;
        if (!c->listen_)
            return SWOFTY_VOICE_NOT_RECOGNISER;
        if (text && std::strlen(text) > voice::TEXT_BYTES)
            return SWOFTY_VOICE_BAD_TEXT;
        c->heard_.push_back({text ? text : "", confidence});
        return SWOFTY_VOICE_OK;
    }

    static int t_commands(char *out, size_t cap, size_t *len)
    {
        Voice *c = current();
        if (!c)
            return SWOFTY_VOICE_OFF;
        std::string all;
        for (auto &g : c->game_)
            all += g.phrase + '\n';
        for (auto &a : c->added_)
            all += a + '\n';
        if (len)
            *len = all.size();
        if (!out || cap < all.size() + 1)
            return SWOFTY_VOICE_TOO_SMALL;
        std::memcpy(out, all.c_str(), all.size() + 1);
        return SWOFTY_VOICE_OK;
    }

    static int t_add(const char *phrase, uint32_t *id)
    {
        Voice *c = current();
        if (!c)
            return SWOFTY_VOICE_OFF;
        if (!phrase || !*phrase || std::strlen(phrase) >= voice::PHRASE_BYTES)
            return SWOFTY_VOICE_BAD_TEXT;
        std::string k = key(phrase);
        size_t i = 0;
        while (i < c->added_.size() && key(c->added_[i]) != k)
            i++;
        if (i == c->added_.size()) {
            if (i >= voice::COMMANDS)
                return SWOFTY_VOICE_FULL;
            c->added_.emplace_back(phrase);
        }
        if (id)
            *id = voice::ID_BIT | uint32_t(i + 1);
        return SWOFTY_VOICE_OK;
    }

    static int t_state()
    {
        Voice *c = current();
        if (!c)
            return SWOFTY_VOICE_STATE_OFF;
        if (!c->listen_)
            return SWOFTY_VOICE_STATE_GAME;
        return c->listening_ ? SWOFTY_VOICE_STATE_LISTENING : SWOFTY_VOICE_STATE_IDLE;
    }

    static int t_run(const char *command)
    {
        Voice *c = current();
        if (!c)
            return SWOFTY_VOICE_OFF;
        if (!command || !*command || std::strlen(command) > voice::TEXT_BYTES)
            return SWOFTY_VOICE_BAD_TEXT;
        if (!c->recognition_)
            return SWOFTY_VOICE_NOT_ACTIVE;
        std::string k = key(command);
        for (auto &g : c->game_)
            if (g.name == command || (!k.empty() && key(g.phrase) == k)) {
                c->ran_.push_back(g.name);
                return SWOFTY_VOICE_OK;
            }
        return SWOFTY_VOICE_NOT_ACTIVE;
    }

    SwoftyApi api_{};
    SwoftyHooks hooks_{};
    SwoftyVoice table_{};
    const SwoftyApi *previous_ = nullptr;
    std::vector<Handler> handlers_;
    std::vector<GameCommand> game_;
    std::vector<std::string> ran_, added_;
    std::vector<std::pair<std::string, float>> heard_;
    SwoftyVoiceListenFn listen_ = nullptr;
    void *user_ = nullptr;
    uint32_t next_token_ = 0;
    bool live_ = true, recognition_ = true, listening_ = false;
};

}
