#pragma once

#include <swofty/systems/voice.hpp>

#include "core/runtime/utf8.hpp"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <deque>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

// The voice commands module's logic (core/audio/voice.cpp, docs/reference/std/voice.md, re/db/subsystems/voice.md):
// the game's keyword lists as the game hands them to its recogniser, the addons' commands, the match of what the
// recogniser heard, and the actions the core's recogniser runs on the game's speech update.

namespace swofty_core::voice {

namespace vc = swofty::voice;

// The game's speech module, read through the config pointer its recogniser factory gets (module + 0x30).
inline constexpr size_t CONFIG_STATUS = 0x8, CONFIG_ALLOCATOR = 0x138, CONFIG_ON_RESULT = 0x170;
inline constexpr size_t MODULE_CONFIG = 0x30, MODULE_ON_UI_ACTION = 0x86b20, MODULE_ON_UI_ACTION_CTX = 0x86b28;
inline constexpr int32_t STATUS_READY = 4;
inline constexpr uint32_t UI_RECOGNISED = 1, UI_RECOGNISED_HIDDEN = 2;
inline constexpr size_t LIST_PHRASES = 36, LISTS = 5, RESULT_TEXT = 0x40;
inline constexpr size_t NPOS = ~size_t(0);

// The voice panel (Voice_Build_CommandList): the voice commands system's speech module and the panel's rows, the
// module's active keyword list, and the keywords that become rows.
inline constexpr size_t COMMANDS_MODULE = 0x38, COMMANDS_PANEL = 0x90, MODULE_ACTIVE_LIST = 0x86ad0;
inline constexpr size_t LIST_KEYWORDS = 0xc8, KEYWORD_STRIDE = 0xbf0, LIST_KEYWORD_SLOTS = 36;
inline constexpr size_t KEYWORD_DISPLAY = 0x70, KEYWORD_ID = 0xbe0, KEYWORD_FLAGS = 0xbe8;
inline constexpr uint8_t KEYWORD_DEFAULT = 1, KEYWORD_ENABLED = 4;
inline constexpr int32_t LIST_QUERY = 1;
inline constexpr size_t PANEL_ROWS = 10;

// What the game's speech update reads to match a result against the active list (run).
inline constexpr size_t MODULE_RECOGNISER = 0x10, MODULE_LANGUAGE = 0x1a8;
inline constexpr size_t KEYWORD_PHRASES = 0xb8, PHRASE_STRIDE = 0x60, PHRASE_TEXT = 0x18, LANGUAGES = 10;
inline constexpr int32_t STATUS_READY_FALLBACK = 5;

// VoiceRecognitionResult (re/db/structs/VoiceRecognitionResult.h).
struct GameResult {
    uint8_t has_result;
    uint8_t consumed;
    uint8_t flag;
    uint8_t pad[5];
    uint64_t hash;
    void *text_vtable;
    uint64_t text_capacity;
    char *text_ptr;
    char text[RESULT_TEXT];
    float confidence;
    uint32_t pad2;
};
static_assert(sizeof(GameResult) == 0x70);
static_assert(offsetof(GameResult, hash) == 0x08);
static_assert(offsetof(GameResult, text) == 0x28);
static_assert(offsetof(GameResult, confidence) == 0x68);

inline bool fires(std::string_view point) { return point == vc::events::Listen::point || point == vc::events::Command::point; }

inline char lower(char c) { return c >= 'A' && c <= 'Z' ? char(c + 32) : c; }

// The game's phrase hash: FNV-1a 64 over the bytes with A-Z lowered; the empty string is 0.
inline uint64_t phrase_hash(std::string_view s)
{
    if (s.empty())
        return 0;
    uint64_t h = 0xcbf29ce484222325ull;
    for (char c : s)
        h = (h ^ uint8_t(lower(c))) * 0x100000001b3ull;
    return h;
}

// The form two phrases are compared in: letters lowered, ASCII punctuation and spaces as one space, trimmed.
inline std::string key(std::string_view s)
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
        out += lower(c);
    }
    return out;
}

// UTF-8 of 1 .. max bytes with no control character.
inline int check_text(const char *s, size_t max)
{
    if (!s || !*s)
        return SWOFTY_VOICE_BAD_TEXT;
    size_t n = strnlen(s, max + 1);
    if (n > max || utf8_prefix(s, n, max) != n)
        return SWOFTY_VOICE_BAD_TEXT;
    return SWOFTY_VOICE_OK;
}

struct Phrase {
    std::string text, key;
};

inline Phrase phrase(const char *text) { return {text ? text : "", key(text ? text : "")}; }

// The game's keyword lists, as its setup hands them to the recogniser, and the active list's enabled phrases.
class Grammar {
public:
    void add_list(const char *name, const char *const *phrases)
    {
        if (lists_.size() >= LISTS || !name)
            return;
        List l{name, phrase_hash(name), {}};
        for (size_t i = 0; phrases && i < LIST_PHRASES; i++)
            if (phrases[i] && *phrases[i])
                l.phrases.push_back(phrase(phrases[i]));
        lists_.push_back(std::move(l));
    }

    void set_active(uint64_t hash, const char *const *phrases, int count)
    {
        active_hash_ = hash;
        active_.clear();
        for (int i = 0; phrases && i < count && i < int(LIST_PHRASES); i++)
            if (phrases[i] && *phrases[i])
                active_.push_back(phrase(phrases[i]));
    }

    bool has_active() const { return active_hash_ != 0; }
    size_t lists() const { return lists_.size(); }
    size_t active_size() const { return active_.size(); }

    std::string active_name() const
    {
        for (const List &l : lists_)
            if (l.hash == active_hash_)
                return l.name;
        return {};
    }

    const Phrase *match(std::string_view text_key) const
    {
        for (const Phrase &p : active_)
            if (!text_key.empty() && p.key == text_key)
                return &p;
        return nullptr;
    }

    void append(std::string &out) const
    {
        for (const Phrase &p : active_)
            out += p.text + '\n';
    }

private:
    struct List {
        std::string name;
        uint64_t hash;
        std::vector<Phrase> phrases;
    };
    std::vector<List> lists_;
    std::vector<Phrase> active_;
    uint64_t active_hash_ = 0;
};

struct Command {
    uint32_t id;
    std::string addon;
    Phrase phrase;
};

// The rows Voice_Build_CommandList made from the active list, as it picks them; NPOS for no list or a query list
// (the engineer's question), whose rows are its answers.
inline size_t panel_rows(const uint8_t *list)
{
    if (!list || *reinterpret_cast<const int32_t *>(list) == LIST_QUERY)
        return NPOS;
    size_t rows = 0;
    for (size_t i = 0; i < LIST_KEYWORD_SLOTS; i++) {
        const uint8_t *k = list + LIST_KEYWORDS + i * KEYWORD_STRIDE;
        uint64_t name_hash;
        memcpy(&name_hash, k, sizeof name_hash);
        if (!name_hash)
            break;
        uint8_t flags = k[KEYWORD_FLAGS];
        const char *display = *reinterpret_cast<const char *const *>(k + KEYWORD_DISPLAY);
        if ((flags & KEYWORD_ENABLED) && !(flags & KEYWORD_DEFAULT) && display && *display)
            rows++;
    }
    return rows;
}

// A keyword's id: the djb2 hash of its name as speech_recognition.xml spells it (Game_Read_SpeechRecognitionConfig).
inline uint32_t command_id(std::string_view name)
{
    uint32_t h = 5381;
    for (char c : name)
        h = h * 33 + uint8_t(c);
    return h;
}

struct GameCommand {
    uint32_t id = 0;
    uint64_t hash = 0;
    std::string phrase;
};

// The enabled keyword of the active list a command names, by its name or by its phrase in the speech language, with
// the phrase hash the speech update matches; none when the list has no such keyword or no phrase in that language.
inline std::optional<GameCommand> find_command(const uint8_t *list, int32_t language, std::string_view command)
{
    if (!list || language < 0 || size_t(language) >= LANGUAGES || command.empty())
        return std::nullopt;
    uint32_t id = command_id(command);
    std::string want = key(command);
    for (size_t i = 0; i < LIST_PHRASES; i++) {
        const uint8_t *k = list + LIST_KEYWORDS + i * KEYWORD_STRIDE;
        uint8_t flags = k[KEYWORD_FLAGS];
        uint64_t name_hash;
        memcpy(&name_hash, k, sizeof name_hash);
        if (!name_hash || !(flags & KEYWORD_ENABLED) || (flags & KEYWORD_DEFAULT))
            continue;
        const uint8_t *p = k + KEYWORD_PHRASES + size_t(language) * PHRASE_STRIDE;
        uint64_t hash;
        memcpy(&hash, p, sizeof hash);
        const char *text = *reinterpret_cast<const char *const *>(p + PHRASE_TEXT);
        uint32_t kid;
        memcpy(&kid, k + KEYWORD_ID, sizeof kid);
        if (hash && (kid == id || (text && !want.empty() && key(text) == want)))
            return GameCommand{kid, hash, text ? text : ""};
    }
    return std::nullopt;
}

// The panel's pages for a number of rows (Ui_Append_SelectableRow_DisplayNameTick opens a page every PANEL_ROWS).
inline size_t panel_pages(size_t rows) { return (rows + PANEL_ROWS - 1) / PANEL_ROWS; }

// A row's display_name is a string id the panel looks up in the language tables, as the game's rows pass their
// keyword's langdbId (lng_voice_commands_box shows "Box This Lap"); raw text finds nothing and the row shows blank. An
// addon row gets its own id, set to row_label of its phrase through the string overrides before it is appended.
inline std::string row_key(uint32_t id)
{
    char buf[32];
    std::snprintf(buf, sizeof buf, "lng_swofty_voice_%08x", id);
    return buf;
}

// The phrase as the game's rows read: each word's first ASCII letter upper case, the rest as the addon wrote it.
inline std::string row_label(std::string_view phrase)
{
    std::string out(phrase);
    bool start = true;
    for (char &c : out) {
        if (start && c >= 'a' && c <= 'z')
            c = char(c - 32);
        start = c == ' ';
    }
    return out;
}

// The addons' own commands.
class Commands {
public:
    int add(const std::string &addon, const char *text, uint32_t &id)
    {
        id = 0;
        if (int r = check_text(text, vc::PHRASE_BYTES - 1); r != SWOFTY_VOICE_OK)
            return r;
        Phrase p = phrase(text);
        if (p.key.empty())
            return SWOFTY_VOICE_BAD_TEXT;
        for (const Command &c : list_)
            if (c.addon == addon && c.phrase.key == p.key) {
                id = c.id;
                return SWOFTY_VOICE_OK;
            }
        if (list_.size() >= vc::COMMANDS)
            return SWOFTY_VOICE_FULL;
        id = vc::ID_BIT | uint32_t(list_.size() + 1);
        list_.push_back({id, addon, std::move(p)});
        return SWOFTY_VOICE_OK;
    }

    const Command *match(std::string_view text_key) const
    {
        for (const Command &c : list_)
            if (!text_key.empty() && c.phrase.key == text_key)
                return &c;
        return nullptr;
    }

    void append(std::string &out) const
    {
        for (const Command &c : list_)
            out += c.phrase.text + '\n';
    }

    // Every command, in the order they were added, as panel rows.
    std::vector<Command> rows() const { return list_; }

    size_t size() const { return list_.size(); }

private:
    std::vector<Command> list_;
};

// What the core does with what the recogniser heard: run the game's command (game), hand it to the addons (other),
// or tell the game it was not recognised (nothing: empty text).
struct Decision {
    enum class Kind : uint8_t { game, other, nothing } kind = Kind::nothing;
    std::string phrase;
    uint32_t id = 0;
    std::string addon;
};

inline Decision decide(std::string_view text, const Grammar &g, const Commands &c)
{
    Decision d;
    std::string k = key(text);
    if (k.empty())
        return d;
    if (const Phrase *p = g.match(k)) {
        d.kind = Decision::Kind::game;
        d.phrase = p->text;
        return d;
    }
    d.kind = Decision::Kind::other;
    if (const Command *cmd = c.match(k)) {
        d.id = cmd->id;
        d.addon = cmd->addon;
    }
    return d;
}

inline vc::events::Command command_payload(const Decision &d, std::string_view text, float confidence)
{
    vc::events::Command p{};
    p.id = d.id;
    p.confidence = confidence;
    memcpy(p.addon, d.addon.data(), std::min(d.addon.size(), sizeof p.addon - 1));
    memcpy(p.text, text.data(), std::min(text.size(), sizeof p.text - 1));
    return p;
}

// The game's result for a phrase of its active list (hash 0, no text: not recognised).
inline GameResult game_result(std::string_view text, float confidence)
{
    GameResult r{};
    r.has_result = 1;
    r.hash = phrase_hash(text);
    r.text_capacity = RESULT_TEXT;
    size_t n = std::min(text.size(), RESULT_TEXT - 1);
    memcpy(r.text, text.data(), n);
    r.confidence = confidence < 0.0f ? 0.0f : confidence > 1.0f ? 1.0f : confidence;
    return r;
}

// What the core's recogniser does on the game's next speech update.
// A recognised addon command with a row on the panel selects it (UI_RECOGNISED with its id); other handled text shows
// as recognised with no row (UI_RECOGNISED_HIDDEN).
struct Action {
    enum class Kind : uint8_t { post, recognised, not_recognised } kind;
    std::string phrase;
    float confidence = 1.0f;
    uint32_t row = 0;
    uint64_t hash = 0;
};

inline Action action_for(const Decision &d, bool handled, float confidence, bool on_panel = false)
{
    if (d.kind == Decision::Kind::game)
        return {Action::Kind::post, d.phrase, confidence};
    if (d.kind == Decision::Kind::other && handled)
        return {Action::Kind::recognised, {}, confidence, on_panel ? d.id : 0};
    return {Action::Kind::not_recognised, {}, 0.0f};
}

inline int state(bool on, bool installed, bool game_kept, bool has_recogniser, bool listening)
{
    if (!on)
        return SWOFTY_VOICE_STATE_OFF;
    if (installed)
        return listening ? SWOFTY_VOICE_STATE_LISTENING : SWOFTY_VOICE_STATE_IDLE;
    if (game_kept || !has_recogniser)
        return SWOFTY_VOICE_STATE_GAME;
    return SWOFTY_VOICE_STATE_WAITING;
}

// commands(): the active list, then the addons' commands, '\n' after each.
inline int copy_out(const std::string &all, char *out, size_t cap, size_t *len)
{
    if (len)
        *len = all.size();
    if (!out || cap < all.size() + 1)
        return SWOFTY_VOICE_TOO_SMALL;
    memcpy(out, all.data(), all.size());
    out[all.size()] = '\0';
    return SWOFTY_VOICE_OK;
}

}
