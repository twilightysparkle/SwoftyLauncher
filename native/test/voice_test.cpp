// Host unit test for the voice commands module (std lib voice): the game's phrase hash, the phrase match, the keyword
// lists and addon commands, what the core does with heard text, the game commands run finds
// (core/audio/voice_logic.hpp), the helpers in swofty/systems/voice.hpp against a stand-in table, and
// swofty/fake_voice.hpp.
#include "core/audio/voice_logic.hpp"

#include <swofty/fake_voice.hpp>
#include <swofty/systems/voice.hpp>

#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

namespace vl = swofty_core::voice;
namespace vc = swofty::voice;

static int fails;

static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

static_assert(sizeof(SwoftyVoiceRecogniser) == 24 && offsetof(SwoftyVoiceRecogniser, listen) == 16);
static_assert(sizeof(SwoftyVoice) == 56 && offsetof(SwoftyVoice, state) == 40 && offsetof(SwoftyVoice, run) == 48);
static_assert(sizeof(vc::events::Listen) == 12);
static_assert(offsetof(vc::events::Command, id) == 8 && offsetof(vc::events::Command, confidence) == 12 &&
              offsetof(vc::events::Command, addon) == 16 && offsetof(vc::events::Command, text) == 80 &&
              sizeof(vc::events::Command) == 336);

static void hash_and_key()
{
    expect(vl::phrase_hash("box this lap") == 0xd3782dd760720d0bull, "the game's hash of \"box this lap\"");
    expect(vl::phrase_hash("Box This LAP") == vl::phrase_hash("box this lap"), "the hash lowers A-Z");
    expect(vl::phrase_hash("Race") == 0x6de0021fd211f338ull, "the hash of the list name Race");
    expect(vl::phrase_hash("") == 0, "the empty phrase hashes to 0 (not recognised)");
    expect(vl::key("  Box, this LAP!  ") == "box this lap", "key lowers, drops punctuation and trims");
    expect(vl::key("what's   the gap") == "what's the gap", "key keeps apostrophes and folds spaces");
    expect(vl::key("?!").empty(), "key of punctuation only is empty");
}

static std::vector<const char *> race_list()
{
    std::vector<const char *> p(vl::LIST_PHRASES, nullptr);
    p[0] = "box this lap";
    p[1] = "weather forecast";
    p[3] = "fuel status";
    return p;
}

static void grammar()
{
    vl::Grammar g;
    auto list = race_list();
    g.add_list("Race", list.data());
    g.add_list(nullptr, list.data());
    expect(g.lists() == 1, "a list without a name is skipped");
    expect(!g.has_active(), "no active list before the game picks one");
    const char *enabled[] = {"box this lap", "weather forecast"};
    uint64_t race = vl::phrase_hash("Race");
    g.set_active(race, enabled, 2);
    expect(g.has_active() && g.active_size() == 2 && g.active_name() == "Race", "the active list and its phrases");
    expect(g.match(vl::key("Box this lap.")) && g.match(vl::key("Box this lap."))->text == "box this lap",
           "a game phrase matches whatever its case and punctuation");
    expect(!g.match(vl::key("fuel status")), "a phrase the game left out of the active list does not match");
    std::string all;
    g.append(all);
    expect(all == "box this lap\nweather forecast\n", "commands lists the active phrases");
    for (int i = 0; i < 6; i++)
        g.add_list("More", list.data());
    expect(g.lists() == vl::LISTS, "at most five lists, as the game holds");
}

static void commands()
{
    vl::Commands c;
    uint32_t id = 0;
    expect(c.add("a.addon", "Is there space to pit", id) == SWOFTY_VOICE_OK && id == (vc::ID_BIT | 1),
           "an addon command gets an id with the top bit set");
    uint32_t again = 0;
    expect(c.add("a.addon", "is there space to pit?", again) == SWOFTY_VOICE_OK && again == id,
           "adding the same phrase again gives the same id");
    uint32_t other = 0;
    expect(c.add("b.addon", "is there space to pit", other) == SWOFTY_VOICE_OK && other != id,
           "another addon's phrase is its own command");
    expect(c.add("a.addon", "", id) == SWOFTY_VOICE_BAD_TEXT && id == 0, "an empty phrase is refused");
    expect(c.add("a.addon", "?!", id) == SWOFTY_VOICE_BAD_TEXT, "a phrase without a word is refused");
    expect(c.add("a.addon", "line\nbreak", id) == SWOFTY_VOICE_BAD_TEXT, "a control character is refused");
    expect(c.add("a.addon", "\xff\xfe", id) == SWOFTY_VOICE_BAD_TEXT, "invalid UTF-8 is refused");
    std::string longest(vc::PHRASE_BYTES - 1, 'a');
    expect(c.add("a.addon", longest.c_str(), id) == SWOFTY_VOICE_OK, "a phrase of PHRASE_BYTES - 1 bytes fits");
    std::string too_long(vc::PHRASE_BYTES, 'b');
    expect(c.add("a.addon", too_long.c_str(), id) == SWOFTY_VOICE_BAD_TEXT, "a longer phrase is refused");
    for (uint32_t i = 0; i < vc::COMMANDS; i++)
        c.add("a.addon", ("command " + std::to_string(i)).c_str(), id);
    expect(c.add("a.addon", "one too many", id) == SWOFTY_VOICE_FULL && id == 0, "the list holds COMMANDS phrases");
    const vl::Command *m = c.match(vl::key("Is there space to pit"));
    expect(m && m->addon == "a.addon" && m->id == (vc::ID_BIT | 1), "heard text matches the first addon's command");
}

static void decisions()
{
    vl::Grammar g;
    auto list = race_list();
    g.add_list("Race", list.data());
    const char *enabled[] = {"box this lap"};
    g.set_active(vl::phrase_hash("Race"), enabled, 1);
    vl::Commands c;
    uint32_t id = 0;
    c.add("a.addon", "is there space to pit", id);

    vl::Decision game = vl::decide("Box this lap", g, c);
    expect(game.kind == vl::Decision::Kind::game && game.phrase == "box this lap", "a game phrase runs the game's command");
    vl::Action post = vl::action_for(game, false, 0.8f);
    expect(post.kind == vl::Action::Kind::post && post.phrase == "box this lap", "it posts the game's own phrase");
    vl::GameResult r = vl::game_result(post.phrase, 1.5f);
    expect(r.has_result == 1 && r.hash == 0xd3782dd760720d0bull && !strcmp(r.text, "box this lap") && r.confidence == 1.0f,
           "the game's result carries the phrase hash, its text and a confidence clamped to 1");

    vl::Decision ours = vl::decide("is there space to pit", g, c);
    expect(ours.kind == vl::Decision::Kind::other && ours.id == id && ours.addon == "a.addon",
           "an addon command goes to voice.command with its id");
    vc::events::Command p = vl::command_payload(ours, "is there space to pit", 0.7f);
    expect(p.id == id && vc::text(p) == "is there space to pit" && vc::addon(p) == "a.addon" && p.confidence == 0.7f,
           "the voice.command payload");
    expect(vl::action_for(ours, true, 0.7f).kind == vl::Action::Kind::recognised, "handled text shows as recognised");
    expect(vl::action_for(ours, false, 0.7f).kind == vl::Action::Kind::not_recognised, "unhandled text shows as not recognised");

    vl::Decision free = vl::decide("how far is the car in front", g, c);
    expect(free.kind == vl::Decision::Kind::other && free.id == 0 && free.addon.empty(), "free text has id 0");
    vl::Decision none = vl::decide("", g, c);
    vl::Action nothing = vl::action_for(none, true, 1.0f);
    expect(none.kind == vl::Decision::Kind::nothing && nothing.kind == vl::Action::Kind::not_recognised,
           "nothing heard is not recognised");
    expect(vl::game_result(nothing.phrase, nothing.confidence).hash == 0, "not recognised posts hash 0");

    std::string big(300, 'x');
    vc::events::Command clipped = vl::command_payload(free, big, 1.0f);
    expect(vc::text(clipped).size() == sizeof clipped.text - 1, "long text is cut to the payload");
}

struct FakeList {
    std::vector<uint8_t> bytes = std::vector<uint8_t>(vl::LIST_KEYWORDS + 36 * vl::KEYWORD_STRIDE);

    void kind(int32_t k) { memcpy(bytes.data(), &k, sizeof k); }

    void keyword(size_t i, const char *name, const char *display, uint32_t id, uint8_t flags)
    {
        uint8_t *k = bytes.data() + vl::LIST_KEYWORDS + i * vl::KEYWORD_STRIDE;
        memcpy(k, &name, sizeof name);
        memcpy(k + vl::KEYWORD_DISPLAY, &display, sizeof display);
        memcpy(k + vl::KEYWORD_ID, &id, sizeof id);
        k[vl::KEYWORD_FLAGS] = flags;
    }

    void phrase(size_t i, int32_t language, const char *text)
    {
        uint8_t *p = bytes.data() + vl::LIST_KEYWORDS + i * vl::KEYWORD_STRIDE + vl::KEYWORD_PHRASES +
                     size_t(language) * vl::PHRASE_STRIDE;
        uint64_t hash = vl::phrase_hash(text);
        memcpy(p, &hash, sizeof hash);
        memcpy(p + vl::PHRASE_TEXT, &text, sizeof text);
    }
};

static void run_lookup()
{
    constexpr uint8_t on = vl::KEYWORD_ENABLED;
    expect(vl::command_id("Box") == 0x0b87da6eu && vl::command_id("") == 5381u,
           "a keyword's id is the djb2 hash of its name, as the game's grammar reader makes it");
    FakeList l;
    l.keyword(0, "Default", "", vl::command_id("default"), on | vl::KEYWORD_DEFAULT);
    l.keyword(1, "Box", "Box this lap", vl::command_id("Box"), on);
    l.phrase(1, 0, "box this lap");
    l.phrase(1, 3, "boxenstopp");
    l.keyword(2, "Engineer Quiet", "Engineer quiet", vl::command_id("Engineer Quiet"), on);
    l.phrase(2, 0, "engineer quiet");
    l.keyword(3, "Wing Up", "Adjust wing up", vl::command_id("Wing Up"), 0);
    l.phrase(3, 0, "adjust wing up");
    l.keyword(5, "Weather Report", "Weather report", vl::command_id("Weather Report"), on);
    l.phrase(5, 0, "weather report");
    const uint8_t *list = l.bytes.data();

    auto box = vl::find_command(list, 0, "Box");
    expect(box && box->id == vl::command_id("Box") && box->hash == vl::phrase_hash("box this lap") &&
               box->phrase == "box this lap",
           "a command by its name posts the phrase hash of the speech language");
    auto said = vl::find_command(list, 0, "Box, this lap!");
    expect(said && said->id == box->id, "a command by its phrase, matched as heard text is");
    auto de = vl::find_command(list, 3, "Box");
    expect(de && de->hash == vl::phrase_hash("boxenstopp") && de->phrase == "boxenstopp",
           "the name is the same in every language, the phrase is the speech language's");
    expect(!vl::find_command(list, 3, "box this lap"), "a phrase of another language is no command");
    expect(!vl::find_command(list, 0, "box"), "names match exactly as the grammar spells them");
    expect(!vl::find_command(list, 0, "Wing Up") && !vl::find_command(list, 0, "adjust wing up"),
           "a disabled keyword is not run");
    expect(!vl::find_command(list, 0, "default"), "the default keyword is not run");
    expect(vl::find_command(list, 0, "Weather Report").has_value(), "keywords after an empty slot are found");
    expect(!vl::find_command(list, 1, "Box"), "a keyword with no phrase in the speech language is not run");
    expect(!vl::find_command(nullptr, 0, "Box") && !vl::find_command(list, -1, "Box") &&
               !vl::find_command(list, int32_t(vl::LANGUAGES), "Box") && !vl::find_command(list, 0, ""),
           "no list, a language out of range or no command finds nothing");

    vl::Action a{vl::Action::Kind::post, box->phrase, 1.0f, 0, box->hash};
    vl::GameResult r = vl::game_result(a.phrase, a.confidence);
    expect(r.has_result == 1 && r.confidence == 1.0f && !strcmp(r.text, "box this lap"),
           "a run command posts a full-confidence result with its phrase");
}

static void panel()
{
    constexpr uint8_t on = vl::KEYWORD_ENABLED;
    FakeList l;
    l.keyword(0, "Default", "Default", 1, on | vl::KEYWORD_DEFAULT);
    l.keyword(1, "Box", "Box this lap", 2, on);
    l.keyword(2, "Weather", "Weather forecast", 3, on);
    l.keyword(3, "Fuel", "Fuel status", 4, 0);
    l.keyword(4, "Blank", "", 5, on);
    l.keyword(5, "Nameless", nullptr, 6, on);
    l.keyword(7, "After the end", "After the end", 8, on);
    expect(vl::panel_rows(l.bytes.data()) == 2,
           "the panel rows are the enabled keywords with a display name, less the default, up to the first empty slot");
    expect(vl::panel_rows(nullptr) == vl::NPOS, "no active list, no rows to add to");
    l.kind(vl::LIST_QUERY);
    expect(vl::panel_rows(l.bytes.data()) == vl::NPOS, "the engineer's question keeps its own rows");

    FakeList full;
    for (size_t i = 0; i < 36; i++)
        full.keyword(i, "k", "k", uint32_t(i), on);
    expect(vl::panel_rows(full.bytes.data()) == 36, "the builder reads all 36 keywords of a list");

    expect(vl::panel_pages(0) == 0 && vl::panel_pages(10) == 1 && vl::panel_pages(11) == 2 && vl::panel_pages(33) == 4,
           "the panel opens a page every ten rows");

    vl::Commands c;
    uint32_t id = 0;
    for (const char *p : {"is there space to pit", "can we undercut him", "copy"})
        c.add("a.addon", p, id);
    std::vector<vl::Command> rows = c.rows();
    expect(rows.size() == 3 && rows[0].phrase.text == "is there space to pit" && rows[1].id == (vc::ID_BIT | 2),
           "every command is a row, in the order they were added");

    expect(vl::row_key(vc::ID_BIT | 2) == "lng_swofty_voice_80000002" &&
               vl::row_key(vc::ID_BIT | 2) != vl::row_key(vc::ID_BIT | 3),
           "a row's string id is its own and starts lng_ like the game's");
    expect(vl::row_label("can we undercut him") == "Can We Undercut Him" && vl::row_label("box  2 now") == "Box  2 Now" &&
               vl::row_label("") == "" && vl::row_label("DRS on") == "DRS On",
           "a row's label capitalises each word as the game's rows do");

    vl::Decision ours;
    ours.kind = vl::Decision::Kind::other;
    ours.id = vc::ID_BIT | 2;
    expect(vl::action_for(ours, true, 1.0f, true).row == (vc::ID_BIT | 2), "a command with a row selects it");
    expect(vl::action_for(ours, true, 1.0f, false).row == 0, "a command without a row shows as recognised, hidden");
}

static void states_and_copy()
{
    expect(vl::state(false, true, false, true, true) == SWOFTY_VOICE_STATE_OFF, "off when the module is off");
    expect(vl::state(true, false, false, false, false) == SWOFTY_VOICE_STATE_GAME, "the game's own without a recogniser");
    expect(vl::state(true, false, false, true, false) == SWOFTY_VOICE_STATE_WAITING, "waiting for the game's setup");
    expect(vl::state(true, false, true, true, false) == SWOFTY_VOICE_STATE_GAME, "the game kept its own recogniser");
    expect(vl::state(true, true, false, true, false) == SWOFTY_VOICE_STATE_IDLE, "installed and idle");
    expect(vl::state(true, true, false, true, true) == SWOFTY_VOICE_STATE_LISTENING, "installed and listening");

    char small[4];
    size_t len = 0;
    expect(vl::copy_out("abc\nde\n", small, sizeof small, &len) == SWOFTY_VOICE_TOO_SMALL && len == 7,
           "a short buffer gets the length it needs");
    char out[16];
    expect(vl::copy_out("abc\nde\n", out, sizeof out, &len) == SWOFTY_VOICE_OK && !strcmp(out, "abc\nde\n"),
           "commands copies the list");
    expect(vl::check_text("hello", 5) == SWOFTY_VOICE_OK && vl::check_text("hello!", 5) == SWOFTY_VOICE_BAD_TEXT,
           "text longer than its limit is refused");
}

namespace stand_in {

std::string heard_text, added;
float heard_confidence;
SwoftyVoiceRecogniser registered;
bool withdrawn;
std::string list = "box this lap\nweather forecast\nis there space to pit\n";

int recognise(const SwoftyVoiceRecogniser *r)
{
    registered = r ? *r : SwoftyVoiceRecogniser{};
    withdrawn = r == nullptr;
    return SWOFTY_VOICE_OK;
}

int heard(const char *text, float confidence)
{
    heard_text = text;
    heard_confidence = confidence;
    return SWOFTY_VOICE_OK;
}

int commands(char *out, size_t cap, size_t *len) { return vl::copy_out(list, out, cap, len); }

int add(const char *phrase, uint32_t *id)
{
    added = phrase;
    *id = vc::ID_BIT | 7;
    return SWOFTY_VOICE_OK;
}

int state() { return SWOFTY_VOICE_STATE_LISTENING; }

std::string ran;

int run(const char *command)
{
    ran = command;
    return ran == "Box" ? SWOFTY_VOICE_OK : SWOFTY_VOICE_NOT_ACTIVE;
}

const SwoftyVoice table = {sizeof(SwoftyVoice), SWOFTY_VOICE_VERSION, recognise, heard, commands, add, state, run};
SwoftyVoice old_table = {offsetof(SwoftyVoice, run), SWOFTY_VOICE_VERSION, recognise, heard, commands, add, state, run};

void listen(void *, int) {}

}

static void sdk_helpers()
{
    expect(!vc::available() && vc::recognise(stand_in::listen) == vc::Result::off && vc::state() == vc::State::off,
           "without the table every helper answers off");
    vc::detail::set_table(&stand_in::table);
    expect(vc::available(), "the stand-in table is found");
    int user = 0;
    expect(vc::recognise(stand_in::listen, &user) == vc::Result::ok && !stand_in::withdrawn &&
               stand_in::registered.size == sizeof(SwoftyVoiceRecogniser) && stand_in::registered.user == &user &&
               stand_in::registered.listen == stand_in::listen,
           "recognise passes its size, user and listen function");
    expect(vc::withdraw() == vc::Result::ok && stand_in::withdrawn, "withdraw passes no recogniser");
    expect(vc::heard("Box this lap", 0.9f) == vc::Result::ok && stand_in::heard_text == "Box this lap" &&
               stand_in::heard_confidence == 0.9f,
           "heard passes the text");
    auto list = vc::commands();
    expect(list.size() == 3 && list[2] == "is there space to pit", "commands splits the list");
    stand_in::list.assign(2000, 'y');
    stand_in::list += '\n';
    list = vc::commands();
    expect(list.size() == 1 && list[0].size() == 2000, "commands grows its buffer for a long list");
    vc::Added a = vc::add("is it clear behind");
    expect(a.ok() && a.id == (vc::ID_BIT | 7) && stand_in::added == "is it clear behind", "add returns the id");
    expect(vc::state() == vc::State::listening, "state");
    expect(!strcmp(vc::name(vc::Result::taken), "taken") && !strcmp(vc::name(vc::State::listening), "listening"), "names");
    expect(vc::run("Box") == vc::Result::ok && stand_in::ran == "Box", "run passes the command");
    expect(vc::run("Wing Up") == vc::Result::not_active && !strcmp(vc::name(vc::Result::not_active), "not active"),
           "run passes on not active");
    vc::detail::set_table(&stand_in::old_table);
    stand_in::ran.clear();
    expect(vc::run("Box") == vc::Result::off && stand_in::ran.empty(), "a table without run answers off");
    vc::detail::set_table(nullptr);
    expect(vc::run("Box") == vc::Result::off, "run without the table answers off");
}

static void fake_core()
{
    swofty::fake::Voice fake;
    fake.install();
    fake.game_commands({{"Box", "box this lap"}, {"Engineer Quiet", "engineer quiet"}});
    std::vector<int> opens;
    expect(vc::recognise([](void *u, int on) { static_cast<std::vector<int> *>(u)->push_back(on); }, &opens) == vc::Result::ok &&
               fake.recogniser() && vc::state() == vc::State::idle,
           "the fake takes a recogniser");
    vc::Added undercut = vc::add("can we undercut him");
    expect(undercut.ok() && vc::add("Can we undercut him?").id == undercut.id && fake.added().size() == 1,
           "the fake numbers commands like the core");
    std::vector<uint8_t> listens;
    std::string got;
    uint32_t got_id = 0;
    swofty::events::on<vc::events::Listen>().after(
        [&](const vc::events::Listen &l, const swofty::events::Context &) { listens.push_back(l.on); });
    swofty::events::on<vc::events::Command>().replace([&](vc::events::Command &c, const swofty::events::Context &) {
        got = std::string(vc::text(c));
        got_id = c.id;
        return c.id != 0;
    });
    fake.listen(true);
    expect(opens == std::vector<int>{1} && listens == std::vector<uint8_t>{1} && vc::state() == vc::State::listening,
           "listen calls the recogniser and fires voice.listen");
    expect(vc::heard("can we undercut him", 0.8f) == vc::Result::ok && fake.heard().size() == 1 && fake.heard()[0].second == 0.8f,
           "the fake keeps what the recogniser heard");
    expect(fake.command("can we undercut him") && got == "can we undercut him" && got_id == undercut.id,
           "voice.command carries an added command's id and a handler that acts handles it");
    expect(!fake.command("lovely weather") && got_id == 0, "free text the handler leaves is not handled");
    expect(vc::run("Box") == vc::Result::ok && vc::run("engineer quiet") == vc::Result::ok &&
               fake.ran() == std::vector<std::string>{"Box", "Engineer Quiet"},
           "run takes a game command by name or phrase");
    expect(vc::run("Wing Up") == vc::Result::not_active && fake.ran().size() == 2, "a command not in the list is not active");
    fake.set_recognition(false);
    expect(vc::run("Box") == vc::Result::not_active, "no speech recognition, nothing runs");
    auto list = vc::commands();
    expect(list.size() == 3 && list[0] == "box this lap" && list[2] == "can we undercut him",
           "commands lists the game's then the addons'");
    fake.uninstall();
    expect(vc::run("Box") == vc::Result::off, "an uninstalled fake leaves no table");
}

int main()
{
    hash_and_key();
    grammar();
    commands();
    decisions();
    panel();
    run_lookup();
    states_and_copy();
    sdk_helpers();
    fake_core();
    printf("%s\n", fails ? "FAILED" : "all passed");
    return fails ? 1 : 0;
}
