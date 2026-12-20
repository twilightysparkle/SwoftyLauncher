#include "core/career/my_team/season_move_logic.hpp"

#include <cstdio>
#include <cstring>
#include <utility>

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

using namespace career::my_team::season_move_logic;

// A seat map laid out as the game's: the header's fields at their offsets, the buckets, then one info byte per bucket.
struct SeatMap {
    alignas(16) unsigned char head[0x48] = {};
    std::vector<unsigned char> store;
    size_t buckets = 0, info_offset = 0;
    uint64_t count = 0, mask = 0;
    uintptr_t unreadable = 0;

    SeatMap(const std::vector<std::pair<uint32_t, uint8_t>> &teams, size_t n) : buckets(n)
    {
        store.assign(n * MAP_BUCKET + n + 16, 0);
        size_t slot = 3;
        for (const auto &t : teams) {
            size_t i = slot % n;
            slot += 5;
            uint16_t key = map_key((t.first << 16) | t.second);
            std::memcpy(&store[i * MAP_BUCKET], &key, sizeof key);
            store[n * MAP_BUCKET + i] = static_cast<unsigned char>(1 + i % 3);
        }
        count = teams.size();
        mask = n ? n - 1 : 0;
    }

    uintptr_t buckets_address() const { return reinterpret_cast<uintptr_t>(store.data()); }

    void sync()
    {
        uintptr_t b = buckets ? buckets_address() : reinterpret_cast<uintptr_t>(head) + MAP_MASK;
        uintptr_t info = buckets ? b + buckets * MAP_BUCKET + info_offset : b;
        std::memcpy(head + MAP_BUCKETS, &b, sizeof b);
        std::memcpy(head + MAP_INFO, &info, sizeof info);
        std::memcpy(head + MAP_COUNT, &count, sizeof count);
        std::memcpy(head + MAP_MASK, &mask, sizeof mask);
    }

    uintptr_t address()
    {
        sync();
        return reinterpret_cast<uintptr_t>(head);
    }

    auto reader()
    {
        sync();
        return [this](uintptr_t at, void *out, size_t n) {
            if (unreadable && at >= unreadable && at < unreadable + buckets * MAP_BUCKET)
                return false;
            std::memcpy(out, reinterpret_cast<const void *>(at), n);
            return true;
        };
    }
};

int main()
{
    const uint32_t open = 12, closed = 486, free_agent = NO_TEAM;
    std::vector<Row> rows = {{open, 0}, {open, 1}, {closed, 2}, {closed, 3}, {free_agent, 0}, {7, NO_POSITION}};

    CHECK(has_race_seat(rows, open), "a team with a car in position 0 or 1 holds a race seat");
    CHECK(!has_race_seat(rows, closed), "a team with only reserves in positions 2 and 3 holds none");
    CHECK(has_race_seat(rows, 7), "a row with no position counts as a race seat, as the game's map builder reads it");
    CHECK(!has_race_seat(rows, free_agent), "the no-team key is never a seat");
    CHECK(!has_race_seat(rows, 99), "a team with no rows holds none");

    CHECK(skip(rows, closed << 16), "a move onto the closed team is skipped");
    CHECK(skip(rows, (closed << 16) | 0x10), "the key's low bytes do not matter");
    CHECK(!skip(rows, open << 16), "a move onto a team with a race seat goes ahead");
    CHECK(!skip(rows, NO_TEAM << 16), "a move to no team goes ahead as the game has it");
    CHECK(!skip({}, closed << 16), "an unreadable entrant list goes ahead");

    std::vector<Row> unseated;
    for (uint32_t t = 0; t < 12; ++t)
        for (int pos = 2; pos < 4; ++pos)
            unseated.push_back({t, pos});
    unseated.push_back({free_agent, 0});
    CHECK(!any_race_seat(unseated), "rows where every team sits past the race seats are not a seat table");
    CHECK(!skip(unseated, 3u << 16), "a move onto any team goes ahead when no team holds a seat");
    CHECK(!skip(unseated, 0x00000001u), "a move onto the 00000001 team goes ahead when no team holds a seat");

    std::vector<Row> teamless(48, Row{});
    CHECK(!skip(teamless, 5u << 16), "rows that all lack a team do not skip a move");

    CHECK(any_race_seat(rows), "rows with some seated team are a seat table");
    CHECK(skip(rows, closed << 16), "the closed team of the original case is still skipped");

    {
        Pass pass;
        bool began = false;
        std::vector<Row> released(80, Row{});
        CHECK(!table_for(pass, 0x1000, 100, released, began) && began,
              "a pass that starts with every driver released is not a seat table");
        std::vector<Row> one_seated = released;
        one_seated[0] = {1, 0};
        one_seated[1] = {1, 1};
        CHECK(!table_for(pass, 0x1000, 120, one_seated, began) && !began,
              "the same pass stays unskipped after its own moves seat the player's team");
        CHECK(!(table_for(pass, 0x1000, 130, one_seated, began) && skip(one_seated, 3u << 16)),
              "a later move of that pass onto another team goes ahead");
        CHECK(table_for(pass, 0x1000, 130 + PASS_GAP_MS + 1, rows, began) && began,
              "a call after a pause starts a new pass that reads its own rows");
        CHECK(table_for(pass, 0x2000, 130 + PASS_GAP_MS + 2, rows, began) && began, "another context starts a new pass");
        Pass original;
        CHECK(table_for(original, 0x3000, 10, rows, began) && skip(rows, closed << 16),
              "a pass that starts on a seat table still skips the closed team of the original case");
    }

    CHECK(map_key(0x01dc0000) == 0x01dc, "a team key's map key is its team id");
    CHECK(map_key(0x01dc0001) == 0x41dc, "the team key's two low bits sit on top of the map key");
    CHECK(map_key(0x01dc0010) == 0x01dc, "bits of the team key past the two low ones do not reach the map key");
    CHECK(map_key(NO_TEAM << 16) == NO_TEAM, "the no-team key's map key is 3fff");
    CHECK(team_key_of(map_key(0x01e20000)) == 0x01e20000 && team_key_of(0x41dc) == 0x01dc0001,
          "a map key turns back into the team key it came from");

    {
        SeatMap m({{476, 0}, {477, 0}, {482, 0}, {12, 1}}, 16);
        std::vector<uint16_t> keys;
        CHECK(seat_keys(m.address(), m.reader(), keys) && keys.size() == 4, "the seat map's four teams read");
        CHECK(in_map(keys, 482u << 16) && !skip_by_map(keys, 482u << 16), "a move onto a team in the map goes ahead");
        CHECK(skip_by_map(keys, 486u << 16), "a move onto a team that is not in the map is skipped");
        CHECK(!skip_by_map(keys, (12u << 16) | 1) && skip_by_map(keys, 12u << 16),
              "the map key's kind bits decide: the player's team is in it only with its own kind");
        CHECK(!skip_by_map(keys, NO_TEAM << 16), "a move to no team goes ahead as the game has it");

        std::vector<Row> teamless(127, Row{});
        Pass pass;
        bool began = false;
        CHECK(!table_for(pass, 0x4000, 10, teamless, began) && !skip(teamless, 486u << 16) && skip_by_map(keys, 486u << 16),
              "the 2017 to 2018 case: 127 teamless entrant rows let the move through, the seat map skips it");

        m.count = 5;
        CHECK(!seat_keys(m.address(), m.reader(), keys), "a map whose element count disagrees with its info bytes does not read");
        m.count = 4;
        m.unreadable = m.buckets_address();
        CHECK(!seat_keys(m.address(), m.reader(), keys), "a map whose buckets can't be read does not read");
        m.unreadable = 0;
        m.info_offset = 8;
        CHECK(!seat_keys(m.address(), m.reader(), keys), "info bytes that don't follow whole buckets do not read");
        m.info_offset = 0;
        m.mask = 64;
        CHECK(!seat_keys(m.address(), m.reader(), keys), "a mask past the bucket count does not read");
        m.mask = 15;
        CHECK(seat_keys(m.address(), m.reader(), keys) && keys.size() == 4, "the repaired map reads again");
        CHECK(!seat_keys(0, m.reader(), keys), "no map does not read");
    }

    {
        SeatMap empty({}, 0);
        std::vector<uint16_t> keys = {1};
        CHECK(seat_keys(empty.address(), empty.reader(), keys) && keys.empty(),
              "an empty map, both arrays on its own mask, reads with no team");
        CHECK(skip_by_map(keys, 482u << 16), "every move onto a team is skipped when the map holds none");
        empty.count = 1;
        CHECK(!seat_keys(empty.address(), empty.reader(), keys), "an empty map that counts an element does not read");
    }

    {
        Pass pass;
        CHECK(starts(pass, 0x5000, 100), "the first call starts a pass");
        CHECK(!starts(pass, 0x5000, 200), "a call soon after on the same context is the same pass");
        CHECK(starts(pass, 0x5000, 200 + PASS_GAP_MS + 1), "a call after a pause starts a new pass");
        CHECK(starts(pass, 0x6000, 200 + PASS_GAP_MS + 2), "another context starts a new pass");
    }

    {
        constexpr size_t N = 8;
        std::vector<unsigned char> store(N * RESERVE_BUCKET + N + 16, 0);
        std::vector<uint16_t> drivers = {11, 12};
        alignas(16) unsigned char head[0x40 + RESERVE_MAP] = {};
        auto put = [&](size_t slot, uint16_t team, uintptr_t b, uintptr_t e) {
            std::memcpy(&store[slot * RESERVE_BUCKET], &team, sizeof team);
            std::memcpy(&store[slot * RESERVE_BUCKET + RESERVE_VECTOR_BEGIN], &b, sizeof b);
            std::memcpy(&store[slot * RESERVE_BUCKET + RESERVE_VECTOR_END], &e, sizeof e);
            store[N * RESERVE_BUCKET + slot] = 1;
        };
        uintptr_t d = reinterpret_cast<uintptr_t>(drivers.data());
        put(1, map_key(476u << 16), d, d + 4);
        put(5, map_key(486u << 16), d, d + 4);
        put(6, map_key(12u << 16), d, d);
        uintptr_t buckets = reinterpret_cast<uintptr_t>(store.data()), info = buckets + N * RESERVE_BUCKET;
        uint64_t count = 3, mask = N - 1;
        uintptr_t map = reinterpret_cast<uintptr_t>(head) + RESERVE_MAP;
        std::memcpy(head + RESERVE_MAP + MAP_BUCKETS, &buckets, sizeof buckets);
        std::memcpy(head + RESERVE_MAP + MAP_INFO, &info, sizeof info);
        std::memcpy(head + RESERVE_MAP + MAP_COUNT, &count, sizeof count);
        std::memcpy(head + RESERVE_MAP + MAP_MASK, &mask, sizeof mask);
        auto read = [](uintptr_t at, void *out, size_t n) {
            std::memcpy(out, reinterpret_cast<const void *>(at), n);
            return true;
        };
        std::vector<Reserves> teams;
        CHECK(reserve_teams(map - RESERVE_MAP, read, teams) && teams.size() == 3, "the reserve map's three teams read");
        std::vector<uint16_t> seats = {map_key(476u << 16), map_key(12u << 16)};
        size_t stranded = 0;
        uint16_t who = 0;
        for (const Reserves &r : teams)
            if (strands_reserves(seats, r)) {
                ++stranded;
                who = r.team;
            }
        CHECK(stranded == 1 && who == map_key(486u << 16), "only the team with reserves and no seat in the map is stranded");
        CHECK(strands_reserves({}, teams[0]), "with an empty seat map a team's reserves are stranded");
        count = 2;
        std::memcpy(head + RESERVE_MAP + MAP_COUNT, &count, sizeof count);
        CHECK(!reserve_teams(map - RESERVE_MAP, read, teams), "a reserve map whose count disagrees does not read");
    }

    {
        const uint32_t cadillac = 486u << 16, sauber = 476u << 16, tororosso = 477u << 16;
        std::vector<uint16_t> keys = {map_key(sauber), map_key(tororosso)};
        CHECK(route(keys, sauber, true) == Route::go, "a move onto a team in the map goes ahead");
        CHECK(route(keys, NO_TEAM << 16, true) == Route::go, "a move to no team goes ahead as the game has it");
        CHECK(route(keys, cadillac, true) == Route::park,
              "a move onto the team that is not in the map is seated as a reserve elsewhere, never left without a team");
        CHECK(route(keys, cadillac, false) == Route::skip, "a move with no entrant behind it has nothing to seat");

        uint16_t key = 0;
        CHECK(park_key(keys, map_key(sauber), key) && key == map_key(tororosso), "a reserve is seated off the player's team");
        CHECK(park_key({map_key(sauber)}, map_key(sauber), key) && key == map_key(sauber),
              "the player's team is the last resort when it is the only one in the map");
        CHECK(!park_key({}, map_key(sauber), key), "an empty map has no team to seat a reserve on");
        CHECK(!park_key({static_cast<uint16_t>(NO_TEAM)}, map_key(sauber), key), "the no-team key is never a seat");
        CHECK(parked_seats(0) == SEATS_FULL && parked_seats(1) == SEATS_FULL && parked_seats(2) == 2 && parked_seats(3) == 3,
              "a parked entrant is seen as past the race seats, whatever the team holds");

        std::vector<uint32_t> team_of_entrant(6, NO_TEAM);
        std::vector<uint32_t> moves = {sauber, cadillac, tororosso, cadillac, sauber, tororosso};
        for (size_t i = 0; i < moves.size(); ++i) {
            Route r = route(keys, moves[i], true);
            if (r == Route::go)
                team_of_entrant[i] = moves[i];
            else if (r == Route::park && park_key(keys, map_key(sauber), key))
                team_of_entrant[i] = team_key_of(key);
        }
        size_t unseated = 0;
        for (uint32_t t : team_of_entrant)
            unseated += t == NO_TEAM;
        CHECK(unseated == 0, "after a pass whose moves include the team outside the map no entrant is left without a team");
    }

    {
        const uint32_t sainz = 0x01230000, hamilton = 0x00080001, lindblad = 0x01fb0000;
        CHECK(driver_stat(sainz) != driver_stat(hamilton) && driver_stat(hamilton) != driver_stat(lindblad),
              "the move log names each driver by its own id");
        CHECK(driver_stat(sainz) == 0x123 && driver_stat(hamilton) == 8, "a driver key's id is its high half");
    }

    {
        const uint32_t sauber = 476, cadillac = 486, mercedes = 479;
        std::vector<Row> rows = {{sauber, 0},   {sauber, 1},   {sauber, 2},           {mercedes, 1}, {mercedes, NO_POSITION},
                                 {cadillac, 2}, {cadillac, 3}, {NO_TEAM, NO_POSITION}};
        std::vector<size_t> out = seatless_rows(rows);
        CHECK(out.size() == 2 && out[0] == 5 && out[1] == 6, "only the entrants of a team with no race seat are released first");
        CHECK(seatless_rows({{sauber, 0}, {mercedes, 1}}).empty(), "a grid whose teams all hold a race seat releases nothing");
        CHECK(seatless_rows({{NO_TEAM, NO_POSITION}, {NO_TEAM, 3}}).empty(), "entrants with no team are never released again");
        CHECK(seatless_rows({}).empty(), "no rows, nothing to release");
        CHECK(seatless_rows({{cadillac, 2}, {cadillac, 3}}).size() == 2, "a team of only reserves is released whole");
        CHECK(seatless_rows({{cadillac, NO_POSITION}}).empty(),
              "an entrant with no position holds a race seat as the game counts it");
    }

    return failures ? 1 : 0;
}
