#include "core/audio/voice_logic.hpp"
#include "core/hooks/core_events.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/build_proof.hpp"
#include "core/runtime/loader/core_sets.hpp"
#include "core/runtime/loader/introspection.hpp"
#include "core/runtime/loader/mixin_gate.hpp"
#include "core/runtime/runtime.hpp"
#include "core/runtime/settings.hpp"
#include "core/runtime/stage.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <algorithm>
#include <array>
#include <atomic>
#include <cstring>
#include <deque>
#include <mutex>
#include <optional>
#include <string>

// Voice commands (core/audio/voice_logic.hpp, docs/reference/std/voice.md, re/db/subsystems/voice.md): the game's own
// voice commands with an addon in place of the game's speech recogniser. The core wraps Voice_Create_Recogniser_Thunk:
// when an addon registered as the recogniser before the game sets up speech recognition, the wrap hands back the
// core's recogniser instead of the Speech Platform one. The game then gives it its keyword lists and calls it to start
// and stop listening as the Talk binding and the voice panel decide. The core tells the addon, takes back the text it
// heard, and on the game's next speech update posts the matching command's result through the module's own result
// callback, so the game's own path runs (the panel, the command, the engineer's answer). Other text fires
// voice.command; a handled one shows as recognised through the module's UI action callback (RecognisedHidden),
// anything else as not recognised (the game's default keyword). Without a recogniser the game keeps its own.
// A second wrap, on Voice_Build_CommandList, adds the addons' commands as rows after the game's (the panel pages them,
// ten a page), and a recognised addon command selects its row. run posts a command of the active list
// through the same result callback, so the game runs it as a spoken one. SWOFTY_VOICE=0 turns it off.

namespace {

namespace bp = runtime::build_proof;
namespace vl = swofty_core::voice;
namespace vc = swofty::voice;

constexpr const char *MIXIN = "swofty_core.dll (voice commands)";
constexpr const char *CREATE_FN = "Voice_Create_Recogniser_Thunk";
constexpr const char *const BINDINGS[] = {CREATE_FN};
constexpr bp::Proof LAYOUT{"the speech module layout (config +0x8 status, +0x138 allocator, +0x170 result callback; "
                           "module +0x86b20 UI action callback, +0x86b28 its context; the 0x70-byte result)",
                           bp::bit(bp::Build::kb) | bp::bit(bp::Build::steam_1_0_145)};
constexpr bp::Gate GATE{"[voice] voice commands", &LAYOUT, BINDINGS};
constexpr const char *PANEL_MIXIN = "swofty_core.dll (voice panel rows)";
constexpr const char *BUILD_FN = "Voice_Build_CommandList";
constexpr const char *APPEND_FN = "Ui_Append_SelectableRow_DisplayNameTick";
constexpr const char *const PANEL_BINDINGS[] = {BUILD_FN, APPEND_FN};
constexpr bp::Proof PANEL_LAYOUT{"the voice panel layout (voice commands +0x38 speech module, +0x90 rows; module +0x86ad0 "
                                 "active list; list +0 kind, keywords from +0xc8 of 0xbf0 with +0x70 display name, "
                                 "+0xbe0 id, +0xbe8 flags)",
                                 bp::bit(bp::Build::kb) | bp::bit(bp::Build::steam_1_0_145)};
constexpr bp::Gate PANEL_GATE{"[voice] addon commands on the voice panel", &PANEL_LAYOUT, PANEL_BINDINGS};
constexpr bp::Proof RUN_LAYOUT{"the speech update's match (module +0x10 recogniser, +0x1a8 language index; keyword +0x0 "
                               "name, +0xb8 phrases of 0x60 per language with +0 hash and +0x18 text, +0xbe0 id, the "
                               "djb2 of its name)",
                               bp::bit(bp::Build::kb) | bp::bit(bp::Build::steam_1_0_145)};
constexpr bp::Gate RUN_GATE{"[voice] the game's commands on request", &RUN_LAYOUT};
constexpr int32_t PRIORITY = 0;
constexpr const char *NOUN = "";

using Create = void *(int32_t *config, void *node);
using PostResult = void(vl::GameResult *result);
using UiAction = void(void *ctx, uint32_t kind, uint32_t id, const char *noun, char flag);
using Build = void(void *commands);
using Append = void(void *rows, uint32_t id, const char *display_name);

Create *create_orig = nullptr;
Build *build_orig = nullptr;
Append *append_fn = nullptr;
runtime::loader::MixinGate gate;
std::atomic<bool> wanted{false}, armed{false}, installed{false}, game_kept{false}, listening{false};
std::atomic<bool> panel_wanted{false}, panel_armed{false}, run_held{false};
std::atomic<uint8_t *> config{nullptr};

struct Provider {
    std::string addon;
    void *user = nullptr;
    SwoftyVoiceListenFn listen = nullptr;
};

struct Heard {
    std::string text;
    float confidence;
};

std::mutex lock;
Provider provider;
bool set_up = false;
vl::Grammar grammar;
vl::Commands commands;
std::deque<vl::Action> actions;
std::deque<bool> listen_changes;
std::optional<Heard> heard_text;
std::vector<uint32_t> shown;
std::array<std::array<char, vc::PHRASE_BYTES>, vc::COMMANDS> row_text{};
std::array<std::string, vc::COMMANDS> row_label_set;

bool switched_on()
{
    static const bool on = [] {
        char v[8] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_VOICE", v, sizeof v);
        return !(n && n < sizeof v && !strcmp(v, "0"));
    }();
    return on;
}

bool on() { return switched_on() && runtime::enabled("events", nullptr); }

std::string caller(const void *from)
{
    std::string dll;
    return settings_addon(from, dll);
}

Provider current_provider()
{
    std::lock_guard<std::mutex> g(lock);
    return provider;
}

void tell_provider(bool open)
{
    {
        std::lock_guard<std::mutex> g(lock);
        listen_changes.push_back(open);
    }
    Provider p = current_provider();
    if (p.listen)
        p.listen(p.user, open ? 1 : 0);
}

void post(const vl::Action &a)
{
    auto fn = *reinterpret_cast<PostResult **>(config.load() + vl::CONFIG_ON_RESULT);
    if (!fn)
        return;
    vl::GameResult r = vl::game_result(a.phrase, a.confidence);
    if (a.hash)
        r.hash = a.hash;
    r.text_ptr = r.text;
    fn(&r);
}

void show_recognised(uint32_t row)
{
    uint8_t *module = config.load() - vl::MODULE_CONFIG;
    auto fn = *reinterpret_cast<UiAction **>(module + vl::MODULE_ON_UI_ACTION);
    void *ctx = *reinterpret_cast<void **>(module + vl::MODULE_ON_UI_ACTION_CTX);
    if (fn && ctx)
        fn(ctx, row ? vl::UI_RECOGNISED : vl::UI_RECOGNISED_HIDDEN, row, NOUN, 0);
}

void run(const vl::Action &a)
{
    switch (a.kind) {
    case vl::Action::Kind::post:
    case vl::Action::Kind::not_recognised:
        post(a);
        break;
    case vl::Action::Kind::recognised:
        show_recognised(a.row);
        break;
    }
}

struct Allocator {
    const void *const *vtable;
};

struct ConfigShim {
    uint8_t pad[vl::CONFIG_ALLOCATOR];
    Allocator *allocator;
};

struct Recogniser {
    const void *const *vtable;
};

void *a_free(void *, void *) { return nullptr; }

const void *const ALLOCATOR_VTABLE[8] = {(void *)&a_free, (void *)&a_free, (void *)&a_free, (void *)&a_free,
                                         (void *)&a_free, (void *)&a_free, (void *)&a_free, (void *)&a_free};
Allocator allocator{ALLOCATOR_VTABLE};
ConfigShim shim{{}, &allocator};

void *r_destroy(Recogniser *self, int)
{
    installed = false;
    swofty::log("[voice] the game released the core's recogniser");
    return self;
}

int r_update(Recogniser *)
{
    std::deque<vl::Action> due;
    {
        std::lock_guard<std::mutex> g(lock);
        due.swap(actions);
    }
    for (const vl::Action &a : due)
        run(a);
    return 0;
}

int r_add_list(Recogniser *, const char *name, const char *const *phrases)
{
    std::lock_guard<std::mutex> g(lock);
    grammar.add_list(name, phrases);
    return 0;
}

int r_commit(Recogniser *)
{
    std::lock_guard<std::mutex> g(lock);
    swofty::log("[voice] the game gave the core's recogniser %zu keyword list(s)", grammar.lists());
    return 0;
}

int r_set_active(Recogniser *, const uint64_t *hash, const char *const *phrases, int count)
{
    std::lock_guard<std::mutex> g(lock);
    grammar.set_active(hash ? *hash : 0, phrases, count);
    swofty::log("[voice] active list %s: %zu command(s)", grammar.active_name().c_str(), grammar.active_size());
    return 0;
}

bool r_has_active(Recogniser *)
{
    std::lock_guard<std::mutex> g(lock);
    return grammar.has_active();
}

int r_start(Recogniser *)
{
    bool was = listening.exchange(true);
    if (!was)
        tell_provider(true);
    return was ? 2 : 0;
}

int r_stop(Recogniser *)
{
    bool was = listening.exchange(false);
    if (was)
        tell_provider(false);
    return was ? 2 : 0;
}

int r_kind(Recogniser *) { return 2; }

ConfigShim *r_config(Recogniser *) { return &shim; }

const void *const RECOGNISER_VTABLE[10] = {(void *)&r_destroy,    (void *)&r_update,     (void *)&r_add_list, (void *)&r_commit,
                                           (void *)&r_set_active, (void *)&r_has_active, (void *)&r_start,    (void *)&r_stop,
                                           (void *)&r_kind,       (void *)&r_config};
Recogniser recogniser{RECOGNISER_VTABLE};

void *create_entry(int32_t *cfg, void *node)
{
    Provider p;
    {
        std::lock_guard<std::mutex> g(lock);
        set_up = true;
        p = provider;
    }
    config = reinterpret_cast<uint8_t *>(cfg);
    if (!p.listen || !cfg) {
        game_kept = true;
        swofty::log("[voice] no addon recognises speech: the game keeps its own recogniser");
        return create_orig(cfg, node);
    }
    *reinterpret_cast<int32_t *>(config.load() + vl::CONFIG_STATUS) = vl::STATUS_READY;
    installed = true;
    swofty::log("[voice] %s recognises speech in place of the game's recogniser", p.addon.c_str());
    return &recogniser;
}

int v_recognise(const SwoftyVoiceRecogniser *r)
{
    std::string addon = caller(__builtin_return_address(0));
    if (!on())
        return SWOFTY_VOICE_OFF;
    if (addon.empty())
        return SWOFTY_VOICE_NO_ADDON;
    std::lock_guard<std::mutex> g(lock);
    if (!provider.addon.empty() && provider.addon != addon)
        return SWOFTY_VOICE_TAKEN;
    if (!r || r->size < sizeof(SwoftyVoiceRecogniser) || !r->listen) {
        provider = {};
        swofty::log("[voice] %s withdrew as the recogniser", addon.c_str());
        return SWOFTY_VOICE_OK;
    }
    if (set_up && !installed)
        return SWOFTY_VOICE_LATE;
    provider = {addon, r->user, r->listen};
    swofty::log("[voice] %s is the recogniser", addon.c_str());
    return SWOFTY_VOICE_OK;
}

int v_heard(const char *text, float confidence)
{
    std::string addon = caller(__builtin_return_address(0));
    if (!on())
        return SWOFTY_VOICE_OFF;
    std::lock_guard<std::mutex> g(lock);
    if (addon.empty() || addon != provider.addon)
        return SWOFTY_VOICE_NOT_RECOGNISER;
    if (text && *text && vl::check_text(text, vc::TEXT_BYTES) != SWOFTY_VOICE_OK)
        return SWOFTY_VOICE_BAD_TEXT;
    heard_text = Heard{text ? text : "", confidence};
    return SWOFTY_VOICE_OK;
}

int v_commands(char *out, size_t cap, size_t *len)
{
    if (!on())
        return SWOFTY_VOICE_OFF;
    std::string all;
    {
        std::lock_guard<std::mutex> g(lock);
        grammar.append(all);
        commands.append(all);
    }
    return vl::copy_out(all, out, cap, len);
}

int v_add(const char *phrase, uint32_t *id)
{
    std::string addon = caller(__builtin_return_address(0));
    if (!on())
        return SWOFTY_VOICE_OFF;
    if (addon.empty())
        return SWOFTY_VOICE_NO_ADDON;
    uint32_t got = 0;
    int r;
    {
        std::lock_guard<std::mutex> g(lock);
        r = commands.add(addon, phrase, got);
    }
    if (id)
        *id = got;
    if (r == SWOFTY_VOICE_OK)
        swofty::log("[voice] %s added the command \"%s\" (%08x)", addon.c_str(), phrase, got);
    return r;
}

int v_state()
{
    bool has;
    {
        std::lock_guard<std::mutex> g(lock);
        has = provider.listen != nullptr;
    }
    return vl::state(on() && armed.load(), installed.load(), game_kept.load(), has, listening.load());
}

int v_run(const char *command)
{
    std::string addon = caller(__builtin_return_address(0));
    if (!on() || !armed.load() || !run_held.load())
        return SWOFTY_VOICE_OFF;
    if (addon.empty())
        return SWOFTY_VOICE_NO_ADDON;
    if (vl::check_text(command, vc::TEXT_BYTES) != SWOFTY_VOICE_OK)
        return SWOFTY_VOICE_BAD_TEXT;
    uint8_t *cfg = config.load();
    if (!cfg)
        return SWOFTY_VOICE_NOT_ACTIVE;
    const uint8_t *module = cfg - vl::MODULE_CONFIG;
    bool ours = installed.load();
    int32_t status = *reinterpret_cast<const int32_t *>(cfg + vl::CONFIG_STATUS);
    if (!ours && (!*reinterpret_cast<void *const *>(module + vl::MODULE_RECOGNISER) ||
                  (status != vl::STATUS_READY && status != vl::STATUS_READY_FALLBACK)))
        return SWOFTY_VOICE_NOT_ACTIVE;
    const uint8_t *list = *reinterpret_cast<const uint8_t *const *>(module + vl::MODULE_ACTIVE_LIST);
    int32_t language = *reinterpret_cast<const int32_t *>(module + vl::MODULE_LANGUAGE);
    std::optional<vl::GameCommand> c = vl::find_command(list, language, command);
    if (!c) {
        swofty::log("[voice] %s asked for the game's command \"%s\": the active list has no such command", addon.c_str(),
                    command);
        return SWOFTY_VOICE_NOT_ACTIVE;
    }
    vl::Action a{vl::Action::Kind::post, c->phrase, 1.0f, 0, c->hash};
    swofty::log("[voice] %s runs the game's command \"%s\" (%s)", addon.c_str(), c->phrase.c_str(), command);
    if (!ours) {
        post(a);
        return SWOFTY_VOICE_OK;
    }
    std::lock_guard<std::mutex> g(lock);
    actions.push_back(std::move(a));
    return SWOFTY_VOICE_OK;
}

const char *row_key_of(const vl::Command &c)
{
    size_t i = (c.id & ~vc::ID_BIT) - 1;
    std::array<char, vc::PHRASE_BYTES> &slot = row_text[i];
    std::string key = vl::row_key(c.id), label = vl::row_label(c.phrase.text);
    if (row_label_set[i] != label) {
        row_label_set[i] = label;
        if (runtime::lang_table()->override_set(nullptr, key.c_str(), label.c_str()) != SWOFTY_ASSET_OK)
            swofty::log("[voice] the row of \"%s\" has no text: the string overrides are unavailable", c.phrase.text.c_str());
    }
    size_t n = std::min(key.size(), slot.size() - 1);
    memcpy(slot.data(), key.data(), n);
    slot[n] = '\0';
    return slot.data();
}

void add_rows(uint8_t *self)
{
    const uint8_t *module = *reinterpret_cast<uint8_t *const *>(self + vl::COMMANDS_MODULE);
    const uint8_t *list = module ? *reinterpret_cast<const uint8_t *const *>(module + vl::MODULE_ACTIVE_LIST) : nullptr;
    size_t game_rows = vl::panel_rows(list);
    std::vector<std::pair<uint32_t, const char *>> rows;
    {
        std::lock_guard<std::mutex> g(lock);
        shown.clear();
        if (game_rows != vl::NPOS)
            for (const vl::Command &c : commands.rows()) {
                shown.push_back(c.id);
                rows.push_back({c.id, row_key_of(c)});
            }
    }
    for (const auto &[id, text] : rows)
        append_fn(self + vl::COMMANDS_PANEL, id, text);
    if (!rows.empty())
        swofty::log("[voice] voice panel: %zu game row(s), %zu addon row(s), %zu page(s)", game_rows, rows.size(),
                    vl::panel_pages(game_rows + rows.size()));
}

void build_entry(void *self)
{
    build_orig(self);
    if (self && installed.load() && append_fn)
        add_rows(static_cast<uint8_t *>(self));
}

const SwoftyVoice table = {sizeof(SwoftyVoice), SWOFTY_VOICE_VERSION, v_recognise, v_heard, v_commands, v_add, v_state, v_run};

void fire_listen(bool open)
{
    vc::events::Listen p{};
    p.on = open ? 1 : 0;
    swofty_core::hooks::events::voice_listen(p);
}

void handle(const Heard &h)
{
    vl::Decision d;
    bool on_panel;
    {
        std::lock_guard<std::mutex> g(lock);
        d = vl::decide(h.text, grammar, commands);
        on_panel = d.id && std::find(shown.begin(), shown.end(), d.id) != shown.end();
    }
    bool handled = false;
    if (d.kind == vl::Decision::Kind::other) {
        vc::events::Command p = vl::command_payload(d, h.text, h.confidence);
        handled = !swofty_core::hooks::events::voice_command(p);
    }
    vl::Action a = vl::action_for(d, handled, h.confidence, on_panel);
    swofty::log("[voice] heard \"%s\": %s", h.text.c_str(),
                d.kind == vl::Decision::Kind::game ? ("the game's command \"" + d.phrase + "\"").c_str()
                : handled                          ? "handled by an addon"
                                                   : "not recognised");
    std::lock_guard<std::mutex> g(lock);
    actions.push_back(std::move(a));
}

std::vector<runtime::CoreMixins> voice_mixins()
{
    std::vector<runtime::CoreMixins> out;
    if (gate.offered() || !runtime::code_ready())
        return out;
    gate.offer();
    if (!on()) {
        swofty::log("[voice] voice commands off (%s)", switched_on() ? "the events feature is off" : "SWOFTY_VOICE=0");
        return out;
    }
    if (!runtime::holds(GATE))
        return out;
    wanted = true;
    run_held = runtime::holds(RUN_GATE);
    out.push_back({MIXIN, {{CREATE_FN, SWOFTY_MIXIN_WRAP, PRIORITY, (void *)&create_entry, (void **)&create_orig}}});
    if (!runtime::holds(PANEL_GATE))
        return out;
    append_fn = reinterpret_cast<Append *>(swofty::api->resolve(APPEND_FN));
    if (!append_fn)
        return out;
    panel_wanted = true;
    out.push_back({PANEL_MIXIN, {{BUILD_FN, SWOFTY_MIXIN_WRAP, PRIORITY, (void *)&build_entry, (void **)&build_orig}}});
    return out;
}

void voice_commit()
{
    if (!wanted || !gate.settle())
        return;
    armed = runtime::core_mixins_active(MIXIN);
    swofty::log("[voice] voice commands %s",
                runtime::loader::install_state(armed.load(), "armed: an addon can take the place of the game's "
                                                             "speech recogniser"));
    if (!panel_wanted)
        return;
    panel_armed = armed.load() && runtime::core_mixins_active(PANEL_MIXIN);
    swofty::log("[voice] voice panel rows %s",
                runtime::loader::install_state(panel_armed.load(), "armed: addon commands show on the voice panel"));
}

runtime::loader::FunctionSet voice_core_set{runtime::loader::CoreSetId::voice, voice_mixins, voice_commit};

}

bool runtime::voice_live() { return armed.load() && on(); }

void runtime::voice_tick()
{
    if (!armed.load())
        return;
    std::deque<bool> changes;
    std::optional<Heard> h;
    {
        std::lock_guard<std::mutex> g(lock);
        changes.swap(listen_changes);
        h.swap(heard_text);
    }
    for (bool open : changes)
        fire_listen(open);
    if (h)
        handle(*h);
}

extern "C" __declspec(dllexport) const SwoftyVoice *SwoftyCoreVoice(void) { return &table; }
