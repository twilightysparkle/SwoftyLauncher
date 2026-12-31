// Host unit test of the F1 Manager 2024 plugin ABI (packages/sdk/include/swofty_f1m_api.h): every table's size and
// every entry's offset, as plugins built against version 1 read them on x86-64. A later version only adds entries at
// the end, so all of these stay; SWOFTY_F1M_HAS must tell a version 1 table from a longer one.
#include <swofty_f1m_api.h>

#include <cstddef>
#include <cstdio>
#include <string>

static int fails;

static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

#define AT(type, field, off) expect(offsetof(type, field) == (off), #type "." #field " at " #off)

int main()
{
    expect(sizeof(SwoftyF1mStatus) == 16, "SwoftyF1mStatus is 16 bytes");
    AT(SwoftyF1mStatus, code, 0);
    AT(SwoftyF1mStatus, reason, 8);

    expect(SWOFTY_F1M_OK == 0 && SWOFTY_F1M_UNAVAILABLE == 1 && SWOFTY_F1M_BUSY == 2 && SWOFTY_F1M_REFUSED == 3 &&
               SWOFTY_F1M_FAILED == 4,
           "the status codes keep their values");
    expect(SWOFTY_F1M_IMPORT_LIVE == 0 && SWOFTY_F1M_IMPORT_RELOAD == 1, "the import modes keep their values");
    expect(SWOFTY_F1M_API_VERSION == 1, "the API is version 1");

    AT(SwoftyF1mGame, size, 0);
    AT(SwoftyF1mGame, version, 4);
    AT(SwoftyF1mGame, capability, 8);
    AT(SwoftyF1mGame, state, 16);
    AT(SwoftyF1mGame, subscribe, 24);
    AT(SwoftyF1mGame, unsubscribe, 32);
    AT(SwoftyF1mGame, post, 40);
    AT(SwoftyF1mGame, build, 48);
    AT(SwoftyF1mGame, session_nonce, 56);
    AT(SwoftyF1mGame, granted, 64);
    AT(SwoftyF1mGame, log, 72);
    AT(SwoftyF1mGame, release, 80);
    expect(SWOFTY_F1M_GAME_VERSION == 2 && sizeof(SwoftyF1mGame) == 88,
           "SwoftyF1mGame version 2 is 88 bytes (version 1 ended at log, 80)");

    AT(SwoftyF1mCareer, export_live, 8);
    AT(SwoftyF1mCareer, import_live, 16);
    AT(SwoftyF1mCareer, save_slot, 24);
    AT(SwoftyF1mCareer, load_slot, 32);
    AT(SwoftyF1mCareer, flow_hold, 40);
    AT(SwoftyF1mCareer, flow_release, 48);
    AT(SwoftyF1mCareer, flow_advance_to, 56);
    AT(SwoftyF1mCareer, flow_close_blockers, 64);
    AT(SwoftyF1mCareer, set_human_teams, 72);
    AT(SwoftyF1mCareer, human_teams, 80);
    AT(SwoftyF1mCareer, flow_advance, 88);
    expect(SWOFTY_F1M_CAREER_VERSION == 3 && sizeof(SwoftyF1mCareer) == 96,
           "SwoftyF1mCareer version 3 is 96 bytes (version 1 ended at flow_close_blockers, 72, version 2 at human_teams, 88)");

    AT(SwoftyF1mRace, frame, 8);
    AT(SwoftyF1mRace, set_controllers, 16);
    AT(SwoftyF1mRace, command, 24);
    AT(SwoftyF1mRace, no_pause_layers, 32);
    AT(SwoftyF1mRace, puppet_begin, 40);
    AT(SwoftyF1mRace, puppet_end, 48);
    AT(SwoftyF1mRace, puppet_apply, 56);
    AT(SwoftyF1mRace, puppet_incidents, 64);
    expect(sizeof(SwoftyF1mRace) == 72, "SwoftyF1mRace version 1 is 72 bytes");

    AT(SwoftyF1mBridge, emit, 8);
    AT(SwoftyF1mBridge, serve, 16);
    AT(SwoftyF1mBridge, unserve, 24);
    expect(sizeof(SwoftyF1mBridge) == 32, "SwoftyF1mBridge version 1 is 32 bytes");

    AT(SwoftyF1mHost, size, 0);
    AT(SwoftyF1mHost, version, 4);
    AT(SwoftyF1mHost, plugin, 8);
    AT(SwoftyF1mHost, game, 16);
    AT(SwoftyF1mHost, career, 24);
    AT(SwoftyF1mHost, race, 32);
    AT(SwoftyF1mHost, bridge, 40);
    AT(SwoftyF1mHost, addon, 48);
    AT(SwoftyF1mHost, settings, 56);
    AT(SwoftyF1mHost, storage, 64);
    AT(SwoftyF1mHost, tracks, 72);
    AT(SwoftyF1mHost, ue, 80);
    AT(SwoftyF1mHost, mixin, 88);
    AT(SwoftyF1mHost, paths, 96);
    expect(SWOFTY_F1M_HOST_VERSION == 2 && sizeof(SwoftyF1mHost) == 104,
           "SwoftyF1mHost version 2 is 104 bytes (version 1 ended at bridge, 48)");

    AT(SwoftyF1mSettings, json, 8);
    AT(SwoftyF1mSettings, toggle, 16);
    AT(SwoftyF1mSettings, number, 24);
    AT(SwoftyF1mSettings, text, 32);
    expect(sizeof(SwoftyF1mSettings) == 40, "SwoftyF1mSettings version 1 is 40 bytes");

    AT(SwoftyF1mStorage, read, 8);
    AT(SwoftyF1mStorage, write, 16);
    AT(SwoftyF1mStorage, append, 24);
    AT(SwoftyF1mStorage, remove, 32);
    AT(SwoftyF1mStorage, list, 40);
    expect(sizeof(SwoftyF1mStorage) == 48, "SwoftyF1mStorage version 1 is 48 bytes");

    AT(SwoftyF1mTrack, id, 0);
    AT(SwoftyF1mTrack, key, 8);
    AT(SwoftyF1mTrack, enum_name, 16);
    AT(SwoftyF1mTrack, name, 24);
    AT(SwoftyF1mTrack, addon, 32);
    AT(SwoftyF1mTrack, version, 40);
    AT(SwoftyF1mTrack, hash, 48);
    expect(sizeof(SwoftyF1mTrack) == 56, "SwoftyF1mTrack is 56 bytes");
    AT(SwoftyF1mTracks, count, 8);
    AT(SwoftyF1mTracks, at, 16);
    AT(SwoftyF1mTracks, by_id, 24);
    AT(SwoftyF1mTracks, by_key, 32);
    expect(sizeof(SwoftyF1mTracks) == 40, "SwoftyF1mTracks version 1 is 40 bytes");

    AT(SwoftyF1mUe, find, 8);
    AT(SwoftyF1mUe, all, 16);
    AT(SwoftyF1mUe, path, 24);
    AT(SwoftyF1mUe, get, 32);
    AT(SwoftyF1mUe, set, 40);
    AT(SwoftyF1mUe, call, 48);
    AT(SwoftyF1mUe, hook, 56);
    AT(SwoftyF1mUe, unhook, 64);
    AT(SwoftyF1mUe, property, 72);
    expect(sizeof(SwoftyF1mUe) == 80, "SwoftyF1mUe version 1 is 80 bytes");

    AT(SwoftyF1mMixin, resolve, 8);
    AT(SwoftyF1mMixin, wrap, 16);
    AT(SwoftyF1mMixin, unwrap, 24);
    expect(sizeof(SwoftyF1mMixin) == 32, "SwoftyF1mMixin version 1 is 32 bytes");

    AT(SwoftyF1mPaths, addon_dir, 8);
    AT(SwoftyF1mPaths, data_dir, 16);
    expect(sizeof(SwoftyF1mPaths) == 24, "SwoftyF1mPaths version 1 is 24 bytes");

    SwoftyF1mGame v1{};
    v1.size = sizeof v1;
    const SwoftyF1mGame *g = &v1;
    expect(SWOFTY_F1M_HAS(g, SwoftyF1mGame, log), "a version 1 table has its last entry");
    v1.size = offsetof(SwoftyF1mGame, granted);
    expect(SWOFTY_F1M_HAS(g, SwoftyF1mGame, post) && !SWOFTY_F1M_HAS(g, SwoftyF1mGame, granted),
           "a shorter table has only the entries its size covers");
    g = nullptr;
    expect(!SWOFTY_F1M_HAS(g, SwoftyF1mGame, size), "no table has no entries");

    printf("%s\n", fails ? "FAILED" : "all passed");
    return fails ? 1 : 0;
}
