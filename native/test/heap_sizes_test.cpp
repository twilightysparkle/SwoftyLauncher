// Host-native unit test for the core's heap size table (native/src/core/guards/engine/heap_sizes_logic.hpp): which stock heap each
// factory site recognises, the size it picks from the machine and the heap's env var, the name read from the plain
// factory's frame and the log lines. Built and run by native/test/run_tests.sh heap_sizes.

#include "core/guards/engine/heap_sizes_logic.hpp"

#include <cstdio>
#include <cstring>

namespace hs = runtime::heap_sizes;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

constexpr uint64_t GiB = 1024ull * hs::kMiB;

static const hs::Spec &spec(const char *name)
{
    for (const hs::Spec &s : hs::kHeaps)
        if (!std::strcmp(s.name, name))
            return s;
    std::printf("no spec %s\n", name);
    std::exit(2);
}

int main()
{
    const hs::Spec &audio = spec("AUDIO_BUNDLE"), &save = spec("SAVE_TEMP_ALLOC"), &game = spec("GAME_DEFAULT"),
                   &param = spec("PARAMETER_STUDIO"), &race = spec("RACE"), &actor = spec("ACTOR_MISC_POOL");
    constexpr uint64_t M = hs::kMiB;

    CHECK(audio.stock == 45088768);
    CHECK(save.stock == 78643200);
    CHECK(game.stock == 408944640);
    CHECK(param.stock == 54525952 && param.frame && !std::strcmp(param.frame, "PARAMETER_ST"));
    CHECK(!std::strcmp(param.env, "SWOFTY_PARAMETER_STUDIO_MB"));
    CHECK(race.stock == 20971520 && race.frame && !std::strcmp(race.frame, "RACE"));
    CHECK(!std::strcmp(race.env, "SWOFTY_RACE_HEAP_MB"));
    CHECK(actor.stock == 25165824 && actor.frame && !std::strcmp(actor.frame, "ACTOR_MISC_P"));
    CHECK(!std::strcmp(actor.env, "SWOFTY_ACTOR_MISC_MB"));
    CHECK(!std::strcmp(audio.env, "SWOFTY_AUDIO_BUNDLE_MB"));
    CHECK(!std::strcmp(save.env, "SWOFTY_SAVE_TEMP_MB"));
    CHECK(!std::strcmp(game.env, "SWOFTY_GAME_HEAP_MB"));
    for (size_t a = 0; a < hs::kHeapCount; a++)
        for (size_t b = a + 1; b < hs::kHeapCount; b++)
            CHECK(std::strcmp(hs::kHeaps[a].name, hs::kHeaps[b].name) && std::strcmp(hs::kHeaps[a].env, hs::kHeaps[b].env));

    using F = hs::Factory;
    CHECK(hs::find(F::plain, 43 * M, {0, 0, 2 * M}) == &audio);
    CHECK(!hs::find(F::plain, 43 * M, {1, 0, 2 * M}));
    CHECK(!hs::find(F::plain, 43 * M, {0, 0, 0}));
    CHECK(!hs::find(F::internal, 43 * M, {0, 0, 2 * M}));
    CHECK(!hs::find(F::plain, 96 * M, {0, 0, 2 * M}));
    CHECK(hs::find(F::internal, 75 * M, {1, 0, 0}) == &save);
    CHECK(!hs::find(F::internal, 75 * M, {0, 0, 0}));
    CHECK(!hs::find(F::internal, 75 * M, {1, 100, 0}));
    CHECK(!hs::find(F::internal, 200 * M, {1, 0, 0}));
    CHECK(!hs::find(F::internal, 3 * M, {1, 0, 0}));
    CHECK(!hs::find(F::plain, 75 * M, {1, 0, 0}));
    CHECK(hs::find(F::plain, 390 * M, {1, 100, 0}) == &game);
    CHECK(hs::find(F::plain, 390 * M, {1, 100, 64 * 1024}) == &game);
    CHECK(!hs::find(F::plain, 390 * M, {0, 100, 0}));
    CHECK(!hs::find(F::internal, 390 * M, {1, 100, 0}));
    CHECK(!hs::find(F::plain, 195 * M, {1, 0, 0}) && !hs::find(F::plain, 2600 * M, {1, 100, 0}));
    CHECK(!hs::find(F::plain, 1024 * M, {1, 100, 0}));

    CHECK(hs::find(F::plain, 52 * M, {1, 100, 0}, "PARAMETER_ST") == &param);
    CHECK(hs::find(F::plain, 52 * M, {1, 100, 0}, "PARAMETER_STUDIO") == &param);
    CHECK(!hs::find(F::plain, 52 * M, {1, 100, 0}, "TRACK_INFO"));
    CHECK(!hs::find(F::plain, 52 * M, {1, 100, 0}, "TRACK_INFO??"));
    CHECK(!hs::find(F::plain, 52 * M, {1, 100, 0}, "????????????"));
    CHECK(!hs::find(F::plain, 52 * M, {1, 100, 0}));
    CHECK(!hs::find(F::plain, 52 * M, {0, 100, 0}, "PARAMETER_ST"));
    CHECK(!hs::find(F::internal, 52 * M, {1, 100, 0}, "PARAMETER_ST"));
    CHECK(!hs::find(F::plain, 26 * M, {1, 100, 0}, "PARAMETER_ST"));
    CHECK(hs::find(F::plain, 390 * M, {1, 100, 0}, "GAME_DEFAULT") == &game);

    CHECK(hs::find(F::plain, 20 * M, {1, 100, 0}, "RACE") == &race);
    CHECK(!hs::find(F::plain, 20 * M, {1, 100, 0}, "APP_DEBUGGIN"));
    CHECK(!hs::find(F::plain, 20 * M, {1, 100, 0}, "RACE?wn?????"));
    CHECK(!hs::find(F::plain, 20 * M, {1, 100, 0}, "RACE_STRATEG"));
    CHECK(!hs::find(F::plain, 20 * M, {1, 100, 0}, "RAC"));
    CHECK(!hs::find(F::plain, 20 * M, {1, 100, 0}));
    CHECK(!hs::find(F::plain, 20 * M, {0, 100, 0}, "RACE"));
    CHECK(!hs::find(F::internal, 20 * M, {1, 100, 0}, "RACE"));
    CHECK(!hs::find(F::plain, 10 * M, {1, 100, 0}, "RACE"));

    CHECK(hs::find(F::plain, 24 * M, {1, 100, 0}, "ACTOR_MISC_P") == &actor);
    CHECK(!hs::find(F::plain, 24 * M, {1, 100, 0}, "ACTOR_BULK"));
    CHECK(!hs::find(F::plain, 24 * M, {1, 100, 0}));
    CHECK(!hs::find(F::plain, 24 * M, {0, 100, 0}, "ACTOR_MISC_P"));
    CHECK(!hs::find(F::plain, 12 * M, {1, 100, 0}, "ACTOR_MISC_P"));
    {
        hs::Choice c = hs::choose(actor, nullptr, 32 * GiB);
        CHECK(c.raised(actor) && c.bytes == 64 * M && c.source == hs::Source::ram);
        CHECK(hs::choose(actor, nullptr, 8 * GiB).bytes == 64 * M);
        CHECK(hs::choose(actor, nullptr, 32 * GiB, true).bytes == 64 * M);
        CHECK(!hs::choose(actor, "off", 32 * GiB).raised(actor) && !hs::choose(actor, "24", 32 * GiB).raised(actor));
    }
    {
        hs::Choice c = hs::choose(race, nullptr, 32 * GiB);
        CHECK(c.raised(race) && c.bytes == 64 * M && c.source == hs::Source::ram);
        c = hs::choose(race, nullptr, 8 * GiB);
        CHECK(c.raised(race) && c.bytes == 64 * M && c.source == hs::Source::ram);
        c = hs::choose(race, "128", 32 * GiB);
        CHECK(c.bytes == 128 * M && c.source == hs::Source::env);
        CHECK(hs::choose(race, "99999", 32 * GiB).bytes == 512 * M);
        for (const char *off : {"0", "off", "20", "10"}) {
            c = hs::choose(race, off, 32 * GiB);
            CHECK(!c.raised(race) && c.bytes == race.stock);
        }
        CHECK(hs::choose(race, "21", 32 * GiB).raised(race));
        CHECK(hs::choose(race, "many", 32 * GiB).bad_env);
        c = hs::choose(race, nullptr, 32 * GiB);
        CHECK(hs::apply_line(race, {1, 100, 0}, "RACE", race.stock, c) ==
              "[heap] heap 'RACE' (virtual 1, pagesize 0): size 20971520 -> 67108864 bytes (64 MiB usable, default)");
        CHECK(hs::armed_line(race, c) ==
              "[heap] RACE heap armed: 64 MiB usable instead of the game's 20 MiB when system/memory_map.xml is read; the game's "
              "heap error text prints HeapSize as half of that (32 MiB)");
        CHECK(hs::kept_line(race, "0") == "[heap] RACE heap kept at the game's 20 MiB (SWOFTY_RACE_HEAP_MB=0)");
    }
    {
        hs::Choice c = hs::choose(param, nullptr, 32 * GiB);
        CHECK(c.raised(param) && c.bytes == 512 * M && c.source == hs::Source::ram);
        c = hs::choose(param, nullptr, 16226 * M, true);
        CHECK(c.raised(param) && c.bytes == 768 * M && c.source == hs::Source::room);
        CHECK(hs::choose(param, nullptr, 14 * GiB, true).bytes == 512 * M);
        CHECK(hs::choose(param, nullptr, 8 * GiB, true).bytes == 256 * M);
        CHECK(hs::choose(param, nullptr, 0, true).bytes == 512 * M);
        CHECK(hs::choose(param, "300", 32 * GiB, true).bytes == 300 * M);
        CHECK(!hs::choose(param, "off", 32 * GiB, true).raised(param));
        CHECK(hs::choose(game, nullptr, 32 * GiB, true).bytes == hs::choose(game, nullptr, 32 * GiB).bytes);
        c = hs::choose(param, nullptr, 8 * GiB);
        CHECK(c.raised(param) && c.bytes == 256 * M && c.source == hs::Source::small_ram);
        c = hs::choose(param, "300", 32 * GiB);
        CHECK(c.bytes == 300 * M && c.source == hs::Source::env);
        CHECK(hs::choose(param, "99999", 32 * GiB).bytes == 1024 * M);
        for (const char *off : {"0", "off", "52", "26"}) {
            c = hs::choose(param, off, 32 * GiB);
            CHECK(!c.raised(param) && c.bytes == param.stock);
        }
        CHECK(hs::choose(param, "53", 32 * GiB).raised(param));
        CHECK(hs::choose(param, "lots", 32 * GiB).bad_env);
        c = hs::choose(param, nullptr, 32 * GiB);
        CHECK(hs::armed_line(param, c) ==
              "[heap] PARAMETER_STUDIO heap armed: 512 MiB usable instead of the game's 52 MiB when "
              "system/memory_map.xml is read; the game's heap error text prints HeapSize as half of that "
              "(256 MiB)");
        CHECK(hs::reports_half(param) && hs::reports_half(game) && !hs::reports_half(audio) && !hs::reports_half(save));
        CHECK(hs::armed_line(audio, hs::choose(audio, nullptr, 32 * GiB)).find("half") == std::string::npos);
        CHECK(hs::apply_line(param, {1, 100, 0}, "PARAMETER_ST", param.stock, c) ==
              "[heap] heap 'PARAMETER_ST' (virtual 1, pagesize 0): size 54525952 -> 536870912 bytes (512 MiB usable, default)");
    }
    {
        hs::Choice c = hs::choose(audio, nullptr, 32 * GiB);
        CHECK(c.raised(audio) && c.source == hs::Source::ram && c.bytes == 96 * M && !c.bad_env);
        CHECK(hs::choose(audio, "", 16 * GiB).bytes == 96 * M);
        CHECK(hs::choose(audio, nullptr, 12 * GiB).bytes == 96 * M);
        c = hs::choose(audio, nullptr, 8 * GiB);
        CHECK(c.raised(audio) && c.source == hs::Source::small_ram && c.bytes == 64 * M);
        CHECK(hs::choose(audio, nullptr, 0).bytes == 96 * M);
        c = hs::choose(audio, "128", 8 * GiB);
        CHECK(c.raised(audio) && c.source == hs::Source::env && c.bytes == 128 * M);
        CHECK(hs::choose(audio, "101", 32 * GiB).bytes == 102 * M);
        CHECK(hs::choose(audio, "100000", 32 * GiB).bytes == 512 * M);
        CHECK(hs::choose(audio, "44", 32 * GiB).raised(audio));
        for (const char *off : {"43", "20", "0", "off"}) {
            c = hs::choose(audio, off, 32 * GiB);
            CHECK(!c.raised(audio) && c.bytes == audio.stock);
        }
        c = hs::choose(audio, "lots", 32 * GiB);
        CHECK(c.bad_env && c.raised(audio) && c.bytes == 96 * M);
        c = hs::choose(audio, "96MB", 8 * GiB);
        CHECK(c.bad_env && c.bytes == 64 * M);
        for (const char *mb : {"64", "96", "101", "128", "512"}) {
            c = hs::choose(audio, mb, 32 * GiB);
            CHECK(c.bytes % audio.page == 0 && c.bytes >= std::strtoull(mb, nullptr, 10) * M);
        }
    }
    {
        hs::Choice c = hs::choose(save, nullptr, 32 * GiB);
        CHECK(c.raised(save) && c.bytes == 512 * M && c.source == hs::Source::ram);
        c = hs::choose(save, nullptr, 8 * GiB);
        CHECK(c.bytes == 320 * M && c.source == hs::Source::small_ram);
        CHECK(hs::choose(save, "", 32 * GiB).bytes == 512 * M);
        for (const char *off : {"0", "off", "75", "64"}) {
            c = hs::choose(save, off, 32 * GiB);
            CHECK(!c.raised(save) && c.bytes == save.stock);
        }
        c = hs::choose(save, "300", 32 * GiB);
        CHECK(c.raised(save) && c.bytes == 300 * M && c.source == hs::Source::env);
        CHECK(hs::choose(save, "9999", 32 * GiB).bytes == 1024 * M);
        c = hs::choose(save, "lots", 32 * GiB);
        CHECK(c.bad_env && c.raised(save) && c.bytes == 512 * M);
        CHECK(hs::choose(save, "12x", 32 * GiB).bad_env);
    }
    {
        hs::Choice c = hs::choose(game, nullptr, 32 * GiB);
        CHECK(c.raised(game) && c.bytes == 1024 * M && c.source == hs::Source::ram);
        c = hs::choose(game, nullptr, 8 * GiB);
        CHECK(c.raised(game) && c.bytes == 1024 * M && c.source == hs::Source::ram);
        CHECK(hs::choose(game, nullptr, 0).bytes == 1024 * M);
        c = hs::choose(game, "1536", 8 * GiB);
        CHECK(c.bytes == 1536 * M && c.source == hs::Source::env);
        CHECK(hs::choose(game, "99999", 32 * GiB).bytes == 2600 * M);
        for (const char *off : {"0", "off", "390", "100"}) {
            c = hs::choose(game, off, 32 * GiB);
            CHECK(!c.raised(game) && c.bytes == game.stock);
        }
        CHECK(hs::choose(game, "391", 32 * GiB).bytes == 391 * M);
        CHECK(hs::choose(game, "big", 32 * GiB).bad_env);
        CHECK(hs::source_text(game, hs::Source::env) == "SWOFTY_GAME_HEAP_MB");
    }
    {
        hs::Choice c = hs::choose(audio, nullptr, 32 * GiB);
        CHECK(hs::apply_line(audio, {0, 0, 2 * M}, "AUDIO_BUNDLE", audio.stock, c) ==
              "[audio] heap 'AUDIO_BUNDLE' (virtual 0, pagesize 2097152): size 45088768 -> 100663296 bytes (96 MiB usable, "
              "default)");
        c = hs::choose(save, nullptr, 32 * GiB);
        CHECK(hs::apply_line(save, {1, 0, 0}, "", save.stock, c) ==
              "[saves] temp pool: heap SAVE_TEMP_ALLOC (virtual 1, expand "
              "0%): size 78643200 -> 536870912 bytes (512 MiB usable, default)");
        c = hs::choose(game, "600", 32 * GiB);
        CHECK(hs::apply_line(game, {1, 100, 0}, "GAME_DEFAULT", game.stock, c) ==
              "[heap] heap 'GAME_DEFAULT' (virtual 1, pagesize 0): size 408944640 -> 629145600 bytes (600 MiB usable, "
              "SWOFTY_GAME_HEAP_MB)");
        CHECK(hs::kept_line(audio, nullptr) == "[audio] AUDIO_BUNDLE heap kept at the game's 43 MiB (SWOFTY_AUDIO_BUNDLE_MB=)");
        CHECK(hs::kept_line(save, "off") ==
              "[saves] temp pool: SAVE_TEMP_ALLOC kept at the game's 75 MiB (SWOFTY_SAVE_TEMP_MB=off)");
        CHECK(hs::armed_line(game, hs::choose(game, nullptr, 32 * GiB)) ==
              "[heap] GAME_DEFAULT heap armed: 1024 MiB usable instead of the game's 390 MiB when system/memory_map.xml is read; "
              "the game's heap error text prints HeapSize as half of that (512 MiB)");
        CHECK(hs::bad_env_line(save) ==
              "[saves] temp pool: SWOFTY_SAVE_TEMP_MB is not a number of MiB, 0 or off; using the default");
        CHECK(hs::late_line(audio, "window").find("the core loaded at the window stage") != std::string::npos);
        CHECK(hs::unresolved_line(game, "site_X") ==
              "[heap] GAME_DEFAULT heap not raised: site_X does not resolve on this build");
    }
    {
        uint8_t frame[0x100];
        std::memset(frame, 0xcc, sizeof frame);
        const char *name = "AUDIO_BUNDLE";
        for (size_t k = 0; k < hs::kNameLen; k++)
            frame[hs::kNameSlots[k]] = static_cast<uint8_t>(name[k]);
        frame[hs::kNameSlots[hs::kNameLen]] = 0;
        char out[hs::kNameLen + 1];
        hs::frame_name(frame, out);
        CHECK(!std::strcmp(out, "AUDIO_BUNDLE"));
        std::memset(frame, 0x01, sizeof frame);
        hs::frame_name(frame, out);
        CHECK(!std::strcmp(out, "????????????"));
        std::memset(frame, 0, sizeof frame);
        hs::frame_name(frame, out);
        CHECK(!std::strcmp(out, ""));
        // A short name as the factory leaves it: its chars, a 0 after them, the frame's earlier bytes ("unknown") behind.
        const char *before = "unknown";
        for (size_t k = 0; k < 8; k++)
            frame[hs::kNameSlots[k]] = static_cast<uint8_t>(before[k]);
        std::memset(frame + 0x80, 0xcc, 0x30);
        const char *short_name = "RACE";
        for (size_t k = 0; k < 4; k++)
            frame[hs::kNameSlots[k]] = static_cast<uint8_t>(short_name[k]);
        frame[hs::kNameSlots[4]] = 0;
        hs::frame_name(frame, out);
        CHECK(!std::strcmp(out, "RACE"));
        CHECK(hs::find(F::plain, 20 * M, {1, 100, 0}, out) == &race);
        bool distinct = true;
        for (size_t a = 0; a < hs::kNameLen + 1; a++)
            for (size_t b = a + 1; b < hs::kNameLen + 1; b++)
                distinct = distinct && hs::kNameSlots[a] != hs::kNameSlots[b];
        CHECK(distinct);
    }
    if (g_fail) {
        std::printf("%d failure(s)\n", g_fail);
        return 1;
    }
    std::printf("heap sizes test: ok\n");
    return 0;
}
