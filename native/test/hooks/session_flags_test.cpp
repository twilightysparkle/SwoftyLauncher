// Host unit test for the session operations of version 3 (session_flags.hpp) on fake game memory: the red flag shown
// outside races (refused in a race, the countdown held, the two bus messages, withdraw through the vtable's slot 11,
// the game resetting it, the HUD messages it opens and the yellow messages it holds back, held HUD messages the game
// removed or freed before withdraw and flags_red opened again), the garages (the entry lookup through the holders, send_all, a car with no garage), the
// garage exit hold and its release at the session end, the clock pause and resume, and the queue for calls made off
// the flow thread; version 4: the player's charged return, the mode restrictions lifted and put back, and a leave
// placed at the pit exit or the flying lap start. native/test/run_tests.sh session_flags builds and runs it.
#include "core/hooks/session_flags.hpp"
#include "core/frontend/popup/held_messages.hpp"

#include <algorithm>
#include <cfloat>
#include <cstdio>
#include <cmath>
#include <cstring>
#include <deque>
#include <map>
#include <string>
#include <vector>

namespace sf = swofty_core::hooks::session_flags;

static int fails;
static void expect(bool ok, const std::string &what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    fails += !ok;
}

struct TestTag {};
using F = sf::Logic<TestTag>;

struct Call {
    uintptr_t fn, a, b, c;
    uint8_t message = 0;
    uintptr_t message_vt = 0;
};

alignas(16) static uint8_t heap[0x4000];
static std::vector<Call> calls;
static std::map<std::string, uintptr_t> names;
static uintptr_t red_flag_system, garage_system, pit_system;
static int32_t type = 10, option = 2;
static bool flow = true;
static int32_t player = 7;
static sf::LiveRead live_read = sf::LiveRead::ok;
static uint32_t leave_car = SWOFTY_LIVE_NO_CAR, handler_car = SWOFTY_LIVE_NO_CAR;
static std::vector<std::string> popups;
static bool replace_leave = false;
static sf::Place leave_place = sf::Place::as_pressed;
static bool place_site = true;
static std::string leave_message;
static std::vector<std::string> order, logs;
static std::map<std::string, bool> hud_built;
static int open_yellows;

struct FakeHandle {
    void *sys = nullptr, *msg = nullptr;
};
struct FakeMsg {
    std::string id;
    bool alive = true;
    std::vector<FakeHandle *> handles;
};
static std::deque<FakeMsg> game_msgs;
static frontend::popup::HeldMessages<FakeHandle, 4> held;
static int stale_ops, fake_sys;

static FakeMsg *msg_of(const FakeHandle *h) { return static_cast<FakeMsg *>(h->msg); }

static bool listed(const FakeHandle *h)
{
    FakeMsg *m = msg_of(h);
    return m && std::find(m->handles.begin(), m->handles.end(), h) != m->handles.end();
}

static void game_destroy(const std::string &id)
{
    for (FakeMsg &m : game_msgs)
        if (m.alive && m.id == id) {
            m.alive = false;
            for (FakeHandle *h : m.handles)
                h->msg = nullptr;
            m.handles.clear();
        }
}

static void game_free(const std::string &id)
{
    for (FakeMsg &m : game_msgs)
        if (m.alive && m.id == id) {
            m.alive = false;
            m.handles.clear();
        }
}

static bool logged(const std::string &part)
{
    for (const std::string &l : logs)
        if (l.find(part) != std::string::npos)
            return true;
    return false;
}

static uintptr_t at(size_t off) { return reinterpret_cast<uintptr_t>(heap) + off; }
template <class T> static void put(size_t off, T v) { std::memcpy(heap + off, &v, sizeof v); }
template <class T> static T get(size_t off)
{
    T v;
    std::memcpy(&v, heap + off, sizeof v);
    return v;
}

constexpr size_t RFS = 0x100, VT = 0x400, BUS_SLOT = 0x580, BUS_HOLDER = 0x600, BUS = 0x700, CLOCK = 0x800, GS = 0x900,
                 ENTRIES = 0xa00, ENTRY = 0xb00, HOLDER = 0xc00, CAR = 0xd00, RELEASE = 0xf00, PIT = 0x1200, PIT_RECS = 0x1500;
constexpr uintptr_t RESET_FN = 0x1111, POST_FN = 0x2222, RETURN_FN = 0x3333, ADD_FN = 0x4444, REMOVE_FN = 0x5555,
                    DETACH_FN = 0x6666, REGISTER_FN = 0x7777;
constexpr size_t STORE_SLOT = 0x1800, STORE = 0x1900, GROUPS = 0x1d00, GROUP_FL = 0x1e00, GROUP_RTG = 0x1e80,
                 GROUP_OTHER = 0x1f00, RESTR_FL = 0x2000, RESTR_RTG = 0x2100, OPTION_FL = 0x2200, LIST_FL = 0x2380,
                 OPTION_RTG = 0x2400, LIST_RTG = 0x2580, SYS = 0x2800, MARKUP_A = 0x2c00, MARKUP_B = 0x2c40, MARKUP_C = 0x2c80,
                 LISTS = 0x2d00, ITEMS = 0x3400, ITEM = 0x3500, ITEM_TRIGGER = 0x3540;

static void pit_state(uint32_t v, uint32_t st) { put<uint32_t>(PIT_RECS + v * 0x10 + sf::PIT_RECORD_STATE, st); }

static void build_world()
{
    std::memset(heap, 0, sizeof heap);
    names = {{sf::VT_RED_FLAG_SYSTEM, at(VT)}, {sf::VT_STATUS_MESSAGE, 0x7001},
             {sf::VT_WAVED_MESSAGE, 0x7002},   {sf::POST, POST_FN},
             {sf::BUS, at(BUS_SLOT)},          {sf::RETURN_TO_GARAGE, RETURN_FN},
             {sf::RELEASE_TIME, at(RELEASE)},  {sf::ADD_PAUSE, ADD_FN},
             {sf::REMOVE_PAUSE, REMOVE_FN}};
    put<uintptr_t>(RFS, at(VT));
    put<uintptr_t>(VT + sf::RF_RESET_SLOT * 8, RESET_FN);
    put<uintptr_t>(RFS + sf::RF_CLOCK, at(CLOCK));
    put<uintptr_t>(BUS_SLOT, at(BUS_HOLDER));
    put<uintptr_t>(BUS_HOLDER + sf::HOLDER_BUS, at(BUS));
    put<uint8_t>(BUS + sf::BUS_ACTIVE, 1);
    put<uintptr_t>(GS + sf::GS_ENTRIES, at(ENTRIES));
    put<uintptr_t>(GS + sf::GS_ENTRIES_END, at(ENTRIES + 16));
    for (int e = 0; e < 2; e++) {
        put<uintptr_t>(ENTRIES + e * 8, at(ENTRY + e * 0x80));
        for (int s = 0; s < 2; s++) {
            size_t holder = HOLDER + e * 0x20 + s * 0x10, car = CAR + (e * 2 + s) * 0x100;
            put<uintptr_t>(ENTRY + e * 0x80 + sf::ENTRY_HOLDERS[s], at(holder));
            put<uintptr_t>(holder, at(car));
            put<uint8_t>(car + sf::CAR_VEHICLE, uint8_t(4 + e * 2 + s));
        }
    }
    put<uint8_t>(GS + sf::GS_PENDING_RETURN, 0xff);
    for (uint32_t v = 0; v < sf::PIT_RECORD_CARS; v++) {
        put<uintptr_t>(PIT + sf::PIT_RECORDS + v * sf::PIT_RECORD_STRIDE, at(PIT_RECS + v * 0x10));
        put<uint32_t>(PIT_RECS + v * 0x10 + sf::PIT_RECORD_STATE, 1);
    }
    red_flag_system = at(RFS);
    garage_system = at(GS);
    pit_system = at(PIT);
    calls.clear();
}

static uintptr_t list_end(size_t option) { return get<uintptr_t>(option + sf::OPTION_RESTRICTIONS_END); }

static size_t listed_count(size_t option) { return (list_end(option) - get<uintptr_t>(option + sf::OPTION_RESTRICTIONS)) / 8; }

static bool listed_in(size_t option, size_t restriction)
{
    for (uintptr_t a = get<uintptr_t>(option + sf::OPTION_RESTRICTIONS); a < list_end(option); a += 8)
        if (*reinterpret_cast<uintptr_t *>(a) == at(restriction))
            return true;
    return false;
}

static void build_options()
{
    names[sf::OPTIONS_STORE] = at(STORE_SLOT);
    names[sf::DETACH] = DETACH_FN;
    names[sf::REGISTER] = REGISTER_FN;
    put<uintptr_t>(STORE_SLOT, at(STORE));
    put<uintptr_t>(STORE + sf::STORE_GROUPS, at(GROUPS));
    put<uintptr_t>(STORE + sf::STORE_GROUPS_END, at(GROUPS + 3 * sf::STORE_GROUP_STRIDE));
    const size_t groups[] = {GROUP_OTHER, GROUP_FL, GROUP_RTG};
    const uint32_t hashes[] = {0x12345678, 0x45497546, 0x418b46e9};
    for (int i = 0; i < 3; i++) {
        put<uintptr_t>(GROUPS + i * sf::STORE_GROUP_STRIDE + sf::STORE_GROUP, at(groups[i]));
        put<uint32_t>(groups[i] + sf::GROUP_HASH, hashes[i]);
        put<int32_t>(groups[i] + sf::GROUP_TARGET, 1);
        put<int32_t>(groups[i] + sf::GROUP_COUNT, 1);
    }
    put<uintptr_t>(GROUP_FL + sf::GROUP_RESTRICTIONS, at(RESTR_FL));
    put<uintptr_t>(GROUP_FL + sf::GROUP_RESTRICTIONS_END, at(RESTR_FL + 2 * sf::RESTRICTION_SIZE));
    put<uintptr_t>(GROUP_RTG + sf::GROUP_RESTRICTIONS, at(RESTR_RTG));
    put<uintptr_t>(GROUP_RTG + sf::GROUP_RESTRICTIONS_END, at(RESTR_RTG + sf::RESTRICTION_SIZE));
    put<uintptr_t>(RESTR_FL + sf::RESTRICTION_OPTION, at(OPTION_FL));
    put<uintptr_t>(RESTR_FL + sf::RESTRICTION_SIZE + sf::RESTRICTION_OPTION, at(OPTION_FL));
    put<uintptr_t>(RESTR_RTG + sf::RESTRICTION_OPTION, at(OPTION_RTG));
    put<uintptr_t>(OPTION_FL + sf::OPTION_RESTRICTIONS, at(LIST_FL));
    put<uintptr_t>(LIST_FL, 0x9999);
    put<uintptr_t>(LIST_FL + 8, at(RESTR_FL));
    put<uintptr_t>(LIST_FL + 16, at(RESTR_FL + sf::RESTRICTION_SIZE));
    put<uintptr_t>(OPTION_FL + sf::OPTION_RESTRICTIONS_END, at(LIST_FL + 24));
    put<uintptr_t>(OPTION_RTG + sf::OPTION_RESTRICTIONS, at(LIST_RTG));
    put<uintptr_t>(LIST_RTG, at(RESTR_RTG));
    put<uintptr_t>(OPTION_RTG + sf::OPTION_RESTRICTIONS_END, at(LIST_RTG + 8));
}

static void game_detach(uintptr_t r)
{
    uintptr_t option = *reinterpret_cast<uintptr_t *>(r + sf::RESTRICTION_OPTION);
    auto *b = reinterpret_cast<uintptr_t *>(*reinterpret_cast<uintptr_t *>(option + sf::OPTION_RESTRICTIONS));
    auto *&e = *reinterpret_cast<uintptr_t **>(option + sf::OPTION_RESTRICTIONS_END);
    auto *it = std::find(b, e, r);
    if (it != e) {
        std::copy(it + 1, e, it);
        e--;
    }
}

static void game_register(uintptr_t r)
{
    uintptr_t option = *reinterpret_cast<uintptr_t *>(r + sf::RESTRICTION_OPTION);
    auto *&e = *reinterpret_cast<uintptr_t **>(option + sf::OPTION_RESTRICTIONS_END);
    *e++ = r;
}

static size_t record(uint32_t car) { return SYS + sf::RS_RECORDS + car * sf::RS_RECORD_STRIDE; }

static void build_markup()
{
    put<uintptr_t>(SYS + sf::RS_MARKUP, at(MARKUP_A));
    put<uintptr_t>(MARKUP_A + sf::MARKUP_TRACK, at(MARKUP_B));
    put<uintptr_t>(MARKUP_B + sf::MARKUP_CONTAINER, at(MARKUP_C));
    put<uintptr_t>(MARKUP_C + sf::CONTAINER_LISTS, at(LISTS));
    put<uintptr_t>(MARKUP_C + sf::CONTAINER_LISTS_END, at(LISTS + 49 * sf::MARKUP_LIST_STRIDE));
    size_t exit = LISTS + 11 * sf::MARKUP_LIST_STRIDE;
    put<uintptr_t>(exit + sf::MARKUP_LIST_BEGIN, at(ITEMS));
    put<uintptr_t>(exit + sf::MARKUP_LIST_END, at(ITEMS + 8));
    put<uintptr_t>(ITEMS, at(ITEM));
    put<float>(ITEM + sf::ITEM_START, 0.02f);
    put<float>(ITEM + sf::ITEM_END, 0.035f);
    size_t trigger = LISTS + 17 * sf::MARKUP_LIST_STRIDE;
    put<uintptr_t>(trigger + sf::MARKUP_LIST_BEGIN, at(ITEMS + 8));
    put<uintptr_t>(trigger + sf::MARKUP_LIST_END, at(ITEMS + 16));
    put<uintptr_t>(ITEMS + 8, at(ITEM_TRIGGER));
    put<float>(ITEM_TRIGGER + sf::ITEM_START, 0.01f);
    put<float>(ITEM_TRIGGER + sf::ITEM_END, 0.05f);
    put<float>(record(7) + sf::RS_START, 0.93f);
    put<float>(record(7) + sf::RS_END, 0.97f);
}

static void install_env()
{
    sf::Env e;
    e.read = [](uintptr_t a, void *out, size_t n) {
        if (a < at(0) || a + n > at(sizeof heap))
            return false;
        std::memcpy(out, reinterpret_cast<void *>(a), n);
        return true;
    };
    e.write = [](uintptr_t a, const void *in, size_t n) {
        if (a < at(0) || a + n > at(sizeof heap))
            return false;
        std::memcpy(reinterpret_cast<void *>(a), in, n);
        return true;
    };
    e.flow_thread = [] { return flow; };
    e.resolve = [](const char *n) {
        auto it = names.find(n);
        return it == names.end() ? uintptr_t(0) : it->second;
    };
    e.system = [](sf::System s) {
        return s == sf::System::red_flag ? red_flag_system : s == sf::System::garage ? garage_system : pit_system;
    };
    e.session_type = [] { return type; };
    e.red_flag_option = [] { return option; };
    e.live_player = [] { return sf::LivePlayer{live_read, player}; };
    e.fire_leave = [](sf::GarageLeave &l) {
        leave_car = l.car;
        if (handler_car != SWOFTY_LIVE_NO_CAR)
            l.car = handler_car;
        if (!leave_message.empty())
            std::snprintf(l.message, sizeof l.message, "%s", leave_message.c_str());
        l.place = leave_place;
        return !replace_leave;
    };
    e.place_site = [] { return place_site; };
    e.popup = [](const std::string &t, const std::string &b) { popups.push_back(t + "|" + b); };
    e.hud_open = [](const char *id) {
        order.push_back(std::string("open ") + id);
        auto it = hud_built.find(id);
        bool built = it == hud_built.end() || it->second;
        return held.hold([&](FakeHandle *slot) {
            slot->sys = &fake_sys;
            if (!built)
                return;
            game_msgs.emplace_back();
            game_msgs.back().id = id;
            slot->msg = &game_msgs.back();
            game_msgs.back().handles.push_back(slot);
        });
    };
    e.hud_live = [](uint32_t t) { return held.live(t, listed); };
    e.hud_close = [](uint32_t t) {
        return held.close(
            t, listed,
            [](FakeHandle *h) {
                FakeMsg *m = msg_of(h);
                stale_ops += !m || !m->alive;
                order.push_back("close " + (m ? m->id : std::string("?")));
            },
            [](FakeHandle *h) {
                FakeMsg *m = msg_of(h);
                stale_ops += !m || !m->alive;
                if (m)
                    m->handles.erase(std::remove(m->handles.begin(), m->handles.end(), h), m->handles.end());
            });
    };
    e.hud_close_yellow = [] {
        order.push_back("close yellow");
        return open_yellows;
    };
    e.log = [](const std::string &l) { logs.push_back(l); };
    e.call = [](uintptr_t fn, uintptr_t a, uintptr_t b, uintptr_t c) {
        Call k{fn, a, b, c};
        if (fn == POST_FN) {
            std::memcpy(&k.message_vt, reinterpret_cast<void *>(b), 8);
            k.message = reinterpret_cast<uint8_t *>(b)[0x10];
        }
        if (fn == DETACH_FN)
            game_detach(a);
        if (fn == REGISTER_FN)
            game_register(a);
        if (fn == RESET_FN) {
            put<uint8_t>(RFS + sf::RF_STATE, 0);
            order.push_back("reset");
        }
        calls.push_back(k);
        return uint64_t(0);
    };
    F::deps = e;
}

static void red_flag()
{
    build_world();
    F::frame();
    type = 15;
    expect(F::op_show() == SWOFTY_REFUSED && get<uint8_t>(RFS + sf::RF_STATE) == 0, "show refuses in a race session");
    type = 10;
    expect(F::op_show() == SWOFTY_ASSET_OK, "show in practice");
    expect(get<uint8_t>(RFS + sf::RF_STATE) == 1 && get<float>(RFS + sf::RF_COUNTDOWN) == sf::HOLD_S, "state 1, countdown held");
    expect(calls.size() == 2 && calls[0].fn == POST_FN && calls[0].a == at(BUS) && calls[0].message_vt == 0x7001 &&
               calls[0].message == 1 && calls[1].message_vt == 0x7002 && calls[1].message == 0,
           "status {1} and waved {0} posted on the bus");
    expect(F::op_held() == 1, "held");
    expect(F::op_show() == SWOFTY_REFUSED, "a second show is refused");
    put<float>(RFS + sf::RF_COUNTDOWN, 3.0f);
    F::frame();
    expect(get<float>(RFS + sf::RF_COUNTDOWN) == sf::HOLD_S, "the frame holds the countdown");
    expect(F::op_withdraw() == SWOFTY_ASSET_OK && calls.back().fn == RESET_FN && calls.back().a == at(RFS),
           "withdraw calls vtable slot 11 on the system");
    expect(F::op_held() == 0 && F::op_withdraw() == SWOFTY_ASSET_LATE, "nothing held after withdraw");
    F::op_show();
    put<uint8_t>(RFS + sf::RF_STATE, 0);
    F::frame();
    expect(F::op_held() == 0, "a reset by the game drops the hold");
    names.erase(sf::VT_WAVED_MESSAGE);
    expect(F::op_show() == SWOFTY_ASSET_UNAVAILABLE, "unavailable without the waved message vtable");
    int32_t v = -1;
    expect(F::op_frequency(&v) == SWOFTY_ASSET_OK && v == 2, "the red flag option reads");
    option = -1;
    expect(F::op_frequency(&v) == SWOFTY_ASSET_LATE, "an unread option is late");
    option = 2;
}

static void frames(int n)
{
    for (int i = 0; i < n; i++)
        F::frame();
}

static void red_flag_hud()
{
    build_world();
    frames(sf::YELLOW_RELEASE_FRAMES);
    order.clear();
    logs.clear();
    open_yellows = 1;
    F::open_banner = true;
    expect(!F::refuses("flags_yellow"), "no yellow refused before the flag");
    expect(F::watches("flags_yellow_safety_car") && !F::watches("flags_red") && !F::watches(nullptr),
           "the popup wrap keeps copies of the yellow messages only");
    expect(F::op_show() == SWOFTY_ASSET_OK && order.size() == 3 && order[0] == "close yellow" &&
               order[1] == "open red_flag_deployed" && order[2] == "open flags_red",
           "show closes an open yellow, then opens red_flag_deployed and flags_red");
    expect(logged("[race-control] red flag hud: flags_red open, red_flag_deployed open, open yellow messages closed: 1"),
           "the hud line names both open and the yellow closed");
    expect(F::refuses("flags_yellow") && F::refuses("flags_yellow_safety_car") && F::refuses("flags_yellow_virtual_safety_car"),
           "every flags_yellow* is refused while held");
    expect(!F::refuses("flags_red") && !F::refuses("flags_blue") && !F::refuses(nullptr), "other messages are not refused");
    size_t refusals = 0;
    for (const std::string &l : logs)
        refusals += l.find("refused while the red flag is held") != std::string::npos;
    expect(refusals == 1, "the first refusal is logged once");
    order.clear();
    expect(F::op_withdraw() == SWOFTY_ASSET_OK && order.size() == 3 && order[0] == "close flags_red" &&
               order[1] == "close red_flag_deployed" && order[2] == "reset",
           "withdraw closes flags_red and red_flag_deployed before the reset");
    expect(logged("[race-control] red flag hud closed: flags_red closed, red_flag_deployed closed"),
           "the close line names both closed");
    expect(F::refuses("flags_yellow"), "yellows are still refused right after the reset");
    frames(sf::YELLOW_RELEASE_FRAMES - 1);
    expect(F::refuses("flags_yellow"), "and until the last release frame");
    F::frame();
    expect(!F::refuses("flags_yellow"), "yellow messages build again a few frames after the reset");
    hud_built = {{"flags_red", false}};
    open_yellows = 0;
    logs.clear();
    order.clear();
    F::op_show();
    expect(logged("flags_red not built, red_flag_deployed open, open yellow messages closed: 0"),
           "an unbuilt message is logged as not built");
    put<uint8_t>(RFS + sf::RF_STATE, 0);
    order.clear();
    F::frame();
    expect(order.size() == 1 && order[0] == "close red_flag_deployed" && F::refuses("flags_yellow"),
           "a reset by the game closes the built message and keeps the hold");
    frames(sf::YELLOW_RELEASE_FRAMES);
    expect(!F::refuses("flags_yellow"), "the hold ends a few frames after the game's reset");
    hud_built.clear();
    F::op_show();
    F::op_withdraw();
    F::frame();
    put<uint8_t>(RFS + sf::RF_STATE, 0);
    F::op_show();
    frames(sf::YELLOW_RELEASE_FRAMES + 2);
    expect(F::refuses("flags_yellow"), "a show during the release keeps the hold");
    order.clear();
    red_flag_system = 0;
    F::frame();
    expect(order.size() == 2 && order[0] == "close flags_red" && !F::refuses("flags_yellow"),
           "the session end closes the live messages and the hold at once");
    red_flag_system = at(RFS);
    put<uint8_t>(RFS + sf::RF_STATE, 0);
    F::frame();
    F::open_banner = false;
    F::hold_yellow = false;
    order.clear();
    logs.clear();
    F::op_show();
    expect(order.size() == 1 && order[0] == "open flags_red" && logged("red_flag_deployed off (yellow messages not held)") &&
               !F::refuses("flags_yellow"),
           "the banner (off by default) and the yellow hold can be off");
    F::op_withdraw();
    F::open_banner = false;
    F::hold_yellow = true;
    frames(sf::YELLOW_RELEASE_FRAMES);
    expect(held.held() == 0 && stale_ops == 0, "every held message is released and none was touched after the game removed it");
}

static void red_flag_hud_gone()
{
    build_world();
    frames(sf::YELLOW_RELEASE_FRAMES);
    open_yellows = 0;
    pit_state(7, 9);
    stale_ops = 0;
    F::open_banner = true;
    F::op_show();
    game_destroy("flags_red");
    game_destroy("red_flag_deployed");
    order.clear();
    logs.clear();
    F::frame();
    expect(order.empty() && held.held() == 0 && logged("[race-control] the game removed flags_red (the HUD changed)"),
           "a message the game removed is forgotten, and flags_red waits while the player is in the garage");
    frames(sf::HUD_REOPEN_FRAMES * 2);
    expect(order.empty(), "nothing is opened while the player stays in the garage");
    expect(F::op_withdraw() == SWOFTY_ASSET_OK && order.size() == 1 && order[0] == "reset" && stale_ops == 0,
           "withdraw after the game removed both closes nothing and resets");
    expect(logged("red flag hud closed: flags_red already gone, red_flag_deployed already gone"), "the close line says gone");
    order.clear();
    expect(F::op_withdraw() == SWOFTY_ASSET_LATE && order.empty() && stale_ops == 0, "a second withdraw touches nothing");
    frames(sf::YELLOW_RELEASE_FRAMES);

    F::op_show();
    game_destroy("flags_red");
    order.clear();
    expect(F::op_withdraw() == SWOFTY_ASSET_OK && order.size() == 2 && order[0] == "close red_flag_deployed" &&
               order[1] == "reset" && stale_ops == 0,
           "withdraw in the same frame as the removal closes only the live banner");
    frames(sf::YELLOW_RELEASE_FRAMES);

    F::op_show();
    game_free("flags_red");
    game_free("red_flag_deployed");
    order.clear();
    expect(F::op_withdraw() == SWOFTY_ASSET_OK && order.size() == 1 && stale_ops == 0 && held.held() == 0,
           "a message freed without the game's destroy (the handle still set) is neither closed nor released");
    frames(sf::YELLOW_RELEASE_FRAMES);

    F::op_show();
    game_destroy("flags_red");
    game_destroy("red_flag_deployed");
    order.clear();
    red_flag_system = 0;
    F::frame();
    expect(order.empty() && stale_ops == 0 && held.held() == 0 && !F::refuses("flags_yellow"),
           "the session end after the game removed the messages only forgets them");
    red_flag_system = at(RFS);
    put<uint8_t>(RFS + sf::RF_STATE, 0);
    F::frame();

    F::op_show();
    game_destroy("flags_red");
    pit_state(7, 1);
    order.clear();
    logs.clear();
    F::frame();
    expect(order.size() == 1 && order[0] == "open flags_red" && logged("flags_red opened again while the red flag is out"),
           "flags_red opens again once the player is out of the garage");
    game_destroy("flags_red");
    order.clear();
    frames(sf::HUD_REOPEN_FRAMES - 1);
    expect(order.empty(), "a second removal waits before opening again");
    F::frame();
    expect(order.size() == 1 && order[0] == "open flags_red", "and opens it again after the wait");
    order.clear();
    frames(sf::HUD_REOPEN_FRAMES * 2);
    expect(order.empty(), "a live flags_red is left alone");
    order.clear();
    expect(F::op_withdraw() == SWOFTY_ASSET_OK && order.size() == 3 && order[0] == "close flags_red" && stale_ops == 0,
           "withdraw closes the reopened flags_red");
    pit_state(7, 9);
    F::open_banner = false;
    frames(sf::YELLOW_RELEASE_FRAMES);
    expect(held.held() == 0 && stale_ops == 0, "no held slot leaks");
}

static void garages()
{
    build_world();
    F::frame();
    expect(F::op_send(7) == SWOFTY_ASSET_OK && calls.size() == 1 && calls[0].fn == RETURN_FN && calls[0].a == at(ENTRY + 0x80) &&
               calls[0].b == 7 && calls[0].c == 0,
           "send finds the entry through the second holder, no virtualise");
    expect(F::op_send(9) == SWOFTY_ASSET_INVALID, "a car with no garage entry is invalid");
    expect(F::op_send(200) == SWOFTY_ASSET_INVALID, "a vehicle id out of range is invalid");
    calls.clear();
    expect(F::op_send_all() == SWOFTY_ASSET_OK && calls.size() == 4 && calls[0].b == 4 && calls[3].b == 7,
           "send_all sends every car");
    put<uintptr_t>(ENTRY + sf::ENTRY_HOLDERS[0], 0);
    put<uintptr_t>(HOLDER + 0x20 + 0x10, 0);
    calls.clear();
    expect(F::op_send_all() == SWOFTY_ASSET_OK && calls.size() == 2 && calls[0].b == 5 && calls[1].b == 6,
           "a null holder or a holder with no car is skipped");
    expect(F::op_send(4) == SWOFTY_ASSET_INVALID && F::op_send(7) == SWOFTY_ASSET_INVALID, "skipped cars have no entry");
    build_world();
    F::frame();
    garage_system = 0;
    expect(F::op_send(4) == SWOFTY_ASSET_LATE, "late without a garage system");
    names.erase(sf::RETURN_TO_GARAGE);
    expect(F::op_send(4) == SWOFTY_ASSET_UNAVAILABLE, "unavailable without the garage call");
}

static void garage_refusals()
{
    build_world();
    F::frame();
    logs.clear();
    for (uint32_t st : {0u, 9u, 10u, 11u, 12u}) {
        pit_state(5, st);
        calls.clear();
        expect(F::op_send(5) == SWOFTY_REFUSED && calls.empty(),
               "send refuses a car at pit status " + std::to_string(st) + " without a game call");
    }
    expect(logged("[pitlane] send_to_garage: vehicle 5 not sent: it is already in its garage (pit status 12)"),
           "the refusal is logged with the pit status");
    for (uint32_t st : {1u, 8u, 13u}) {
        pit_state(5, st);
        calls.clear();
        expect(F::op_send(5) == SWOFTY_ASSET_OK && calls.size() == 1, "pit status " + std::to_string(st) + " is sent");
    }
    put<uint8_t>(GS + sf::GS_PENDING_RETURN, 6);
    calls.clear();
    expect(F::op_send(6) == SWOFTY_REFUSED && calls.empty() && logged("a Return to Garage is already pending for it"),
           "a car with a Return to Garage pending is refused");
    put<uint8_t>(GS + sf::GS_PENDING_RETURN, 0xff);
    put<uintptr_t>(PIT + sf::PIT_RECORDS + 7 * sf::PIT_RECORD_STRIDE, 0);
    calls.clear();
    expect(F::op_send(7) == SWOFTY_REFUSED && calls.empty() && logged("record does not read (pit status unknown)"),
           "a car whose pit lane record does not read is refused");
    pit_state(4, 99);
    expect(F::op_send(4) == SWOFTY_REFUSED, "a pit status out of range is refused");

    build_world();
    F::frame();
    pit_state(5, 9);
    put<uint8_t>(GS + sf::GS_PENDING_RETURN, 6);
    calls.clear();
    logs.clear();
    expect(F::op_send_all() == SWOFTY_ASSET_OK && calls.size() == 2 && calls[0].b == 4 && calls[1].b == 7,
           "send_all skips the car in its garage and the pending one");
    expect(logged("[pitlane] 2 cars sent to their garages, 2 skipped (the game's Return to Garage refuses them): 5 (pit "
                  "status 9), 6 (pit status 1)"),
           "send_all names the skipped cars");
    for (uint32_t v : {4u, 7u})
        pit_state(v, 0);
    calls.clear();
    expect(F::op_send_all() == SWOFTY_REFUSED && calls.empty(), "send_all with every car refused is refused, no game call");
    pit_system = 0;
    build_world();
    pit_system = 0;
    F::frame();
    calls.clear();
    expect(F::op_send_all() == SWOFTY_REFUSED && calls.empty() && F::op_send(4) == SWOFTY_REFUSED,
           "without the pit lane system nothing is sent");
    pit_system = at(PIT);
}

static void exit_and_clock()
{
    build_world();
    F::frame();
    expect(F::op_hold(1) == SWOFTY_ASSET_OK && get<float>(RELEASE) == FLT_MAX && F::op_exit_held() == 1, "hold writes FLT_MAX");
    expect(F::op_hold(0) == SWOFTY_ASSET_OK && get<float>(RELEASE) == 0.0f && F::op_exit_held() == 0, "release writes 0");
    F::op_hold(1);
    expect(F::op_pause() == SWOFTY_ASSET_OK && calls.back().fn == ADD_FN && calls.back().a == at(CLOCK) && calls.back().b == 4,
           "pause adds reason 4 on the clock");
    size_t n = calls.size();
    expect(F::op_pause() == SWOFTY_ASSET_OK && calls.size() == n && F::op_paused() == 1, "a second pause adds nothing");
    expect(F::op_resume() == SWOFTY_ASSET_OK && calls.back().fn == REMOVE_FN && calls.back().b == 4 && F::op_paused() == 0,
           "resume removes reason 4");
    F::op_pause();
    F::op_show();
    red_flag_system = 0;
    F::frame();
    expect(get<float>(RELEASE) == 0.0f && F::op_exit_held() == 0 && F::op_paused() == 0 && F::op_held() == 0,
           "the session end releases the exit and forgets the pause and the red flag");
    red_flag_system = at(RFS);
    F::frame();
    flow = false;
    expect(F::op_hold(1) == SWOFTY_ASSET_OK && get<float>(RELEASE) == 0.0f, "off the flow thread the hold is queued");
    flow = true;
    F::frame();
    expect(get<float>(RELEASE) == FLT_MAX, "the frame applies the queued hold");
    F::op_hold(0);
}

static void corrections()
{
    build_world();
    F::frame();
    F::op_hold(1);
    put<float>(RELEASE, 0.0f);
    F::frame();
    expect(get<float>(RELEASE) == FLT_MAX, "the frame re-asserts a hold the game reset");
    put<float>(RELEASE, 0.0f);
    F::op_send_all();
    expect(get<float>(RELEASE) == FLT_MAX, "send_all re-asserts the hold");
    put<uint32_t>(CLOCK + sf::CLOCK_MODE, 2);
    size_t n = calls.size();
    expect(F::op_pause() == SWOFTY_ASSET_UNAVAILABLE && calls.size() == n && F::op_paused() == 0,
           "a remote clock is unavailable");
    put<uint32_t>(CLOCK + sf::CLOCK_MODE, 1);
    expect(F::op_pause() == SWOFTY_ASSET_OK, "a local clock pauses");
    F::op_resume();
    pit_state(7, 9);
    F::frame();
    calls.clear();
    pit_state(7, 13);
    F::frame();
    expect(calls.empty(), "LeavingGarage is still in the garage");
    pit_state(7, 14);
    F::frame();
    expect(calls.size() == 1 && calls[0].fn == RETURN_FN && calls[0].b == 7, "a leave under way during the hold is sent back");
    calls.clear();
    F::frame();
    expect(calls.empty(), "sent back once");
    F::op_hold(0);
    pit_state(7, 9);
    F::frame();
    pit_state(7, 1);
    F::frame();
    expect(calls.empty(), "no send back without the hold");
    pit_state(7, 1);
    F::op_hold(1);
    F::frame();
    pit_state(7, 2);
    F::frame();
    expect(calls.empty(), "a car already out when the hold starts stays out");
    F::op_hold(0);
}

static void leave_commands()
{
    build_world();
    F::frame();
    popups.clear();
    expect(sf::leave_action(0x67bee635) == std::nullopt && F::leave(0x67bee635), "track_options_back is not a leave");
    expect(F::leave(sf::CMD_DRIVE_OUT) && popups.empty(), "a leave runs while the exit is open");
    F::op_hold(1);
    expect(!F::leave(sf::CMD_GO_TO_TRACK) && popups.size() == 1 && popups[0].rfind("Pit exit closed|", 0) == 0,
           "held: Go To Track is refused with the default popup");
    leave_message = "Red flag\nWait for the green light.";
    expect(!F::leave(sf::CMD_PROGRAMME) && popups.back() == "Red flag|Wait for the green light.", "a handler's message");
    leave_message.clear();
    F::op_hold(0);
    replace_leave = true;
    expect(!F::leave(sf::CMD_FADE_LEAVE), "a replace handler refuses with the exit open");
    replace_leave = false;
}

static void charged_return()
{
    build_world();
    F::frame();
    logs.clear();
    type = 3;
    expect(F::op_return(7) == SWOFTY_ASSET_OK && calls.size() == 1 && calls[0].fn == RETURN_FN && calls[0].b == 7 &&
               calls[0].c == 1,
           "return_to_garage sends the player's car with virtualise 1");
    expect(logged("vehicle 7 sent to its garage with the game's Return to Garage charge"), "the charged send is logged");
    calls.clear();
    expect(F::op_return(5) == SWOFTY_REFUSED && calls.empty() && logged("vehicle 5 not sent: it is not the player's car"),
           "another car is refused");
    for (int32_t t : {9, 14, 15, 18}) {
        type = t;
        expect(F::op_return(7) == SWOFTY_REFUSED && calls.empty(), "session type " + std::to_string(t) + " is refused");
    }
    type = 6;
    pit_state(7, 9);
    expect(F::op_return(7) == SWOFTY_REFUSED && calls.empty(), "a player already in the garage is refused like send");
    pit_state(7, 1);
    player = -1;
    expect(F::op_return(7) == SWOFTY_REFUSED && calls.empty(), "no player read is refused");
    player = 7;
    expect(F::op_return(200) == SWOFTY_ASSET_INVALID, "a vehicle id out of range is invalid");
    flow = false;
    expect(F::op_return(7) == SWOFTY_ASSET_OK && calls.empty(), "off the flow thread the return is queued");
    flow = true;
    F::frame();
    expect(calls.size() == 1 && calls[0].c == 1, "the frame runs the queued return");
    type = 10;
}

static void restrictions()
{
    build_world();
    build_options();
    F::frame();
    logs.clear();
    expect(F::op_lift(0, 1) == SWOFTY_ASSET_INVALID && F::op_lift(8, 1) == SWOFTY_ASSET_INVALID, "no known bit is invalid");
    expect(F::op_lift(SWOFTY_PIT_RESTRICTION_NO_FLYING_LAP, 1) == SWOFTY_ASSET_OK && calls.size() == 2 &&
               calls[0].fn == DETACH_FN && calls[0].a == at(RESTR_FL) && calls[1].a == at(RESTR_FL + sf::RESTRICTION_SIZE),
           "no_flying_lap: both registered restrictions detached");
    expect(listed_count(OPTION_FL) == 1 && listed_count(OPTION_RTG) == 1,
           "only the other restriction stays on flying_lap_allowed; return_to_garage untouched");
    expect(F::op_lifted() == int(SWOFTY_PIT_RESTRICTION_NO_FLYING_LAP) && logged("no_flying_lap lifted: 2 restriction(s)"),
           "the lift is held and logged");
    calls.clear();
    expect(F::op_lift(SWOFTY_PIT_RESTRICTION_NO_FLYING_LAP, 1) == SWOFTY_ASSET_OK && calls.empty() &&
               logged("no_flying_lap lifted: 0 restriction(s) (already lifted)"),
           "a second lift detaches nothing");
    expect(F::op_lift(SWOFTY_PIT_RESTRICTION_NO_FLYING_LAP | SWOFTY_PIT_RESTRICTION_NO_RETURN_TO_GARAGE, 1) == SWOFTY_ASSET_OK &&
               calls.size() == 1 && calls[0].a == at(RESTR_RTG) && listed_count(OPTION_RTG) == 0 && F::op_lifted() == 3,
           "both bits lift no_return_to_garage too");
    calls.clear();
    expect(F::op_lift(SWOFTY_PIT_RESTRICTION_NO_FLYING_LAP, 0) == SWOFTY_ASSET_OK && calls.size() == 2 &&
               calls[0].fn == REGISTER_FN && listed_in(OPTION_FL, RESTR_FL) &&
               listed_in(OPTION_FL, RESTR_FL + sf::RESTRICTION_SIZE) &&
               F::op_lifted() == int(SWOFTY_PIT_RESTRICTION_NO_RETURN_TO_GARAGE),
           "putting no_flying_lap back registers both again");
    calls.clear();
    red_flag_system = 0;
    F::frame();
    expect(calls.size() == 1 && calls[0].fn == REGISTER_FN && calls[0].a == at(RESTR_RTG) && F::op_lifted() == 0 &&
               logged("the session the restrictions were lifted in ended"),
           "the session end puts the rest back");
    red_flag_system = at(RFS);
    F::frame();

    red_flag_system = 0;
    F::frame();
    calls.clear();
    expect(F::op_lift(SWOFTY_PIT_RESTRICTION_NO_RETURN_TO_GARAGE, 1) == SWOFTY_ASSET_OK && calls.size() == 1,
           "a lift before the session's red flag system is built");
    red_flag_system = at(RFS);
    F::frame();
    F::frame();
    expect(F::op_lifted() == int(SWOFTY_PIT_RESTRICTION_NO_RETURN_TO_GARAGE), "is kept through the session's first frames");
    put<int32_t>(GROUP_RTG + sf::GROUP_COUNT, 0);
    calls.clear();
    expect(F::op_lift(SWOFTY_PIT_RESTRICTION_NO_RETURN_TO_GARAGE, 0) == SWOFTY_ASSET_OK && calls.empty() &&
               logged("no_return_to_garage put back: 0 restriction(s) (the mode no longer applies it)"),
           "a group the mode no longer applies is not registered again");
    expect(F::op_lift(SWOFTY_PIT_RESTRICTION_NO_RETURN_TO_GARAGE, 1) == SWOFTY_ASSET_LATE && F::op_lifted() == 0,
           "a mode that does not apply the restriction is late");
    put<uint32_t>(GROUP_FL + sf::GROUP_HASH, 0);
    put<uint32_t>(GROUP_RTG + sf::GROUP_HASH, 0);
    expect(F::op_lift(3, 1) == SWOFTY_ASSET_LATE && logged("the running mode applies none of the requested restrictions"),
           "a mode without either restriction is late");
    names.erase(sf::DETACH);
    expect(F::op_lift(3, 1) == SWOFTY_ASSET_UNAVAILABLE, "unavailable without the game's detach call");
}

static void placed_leaves()
{
    build_world();
    build_markup();
    pit_state(7, 9);
    F::frame();
    logs.clear();
    type = 2;
    uint32_t run = 0;
    leave_place = sf::Place::pit_exit;
    expect(F::leave(sf::CMD_DRIVE_OUT, run) && run == sf::CMD_FADE_LEAVE && F::place_car == 7,
           "a drive-out placed at the pit exit runs as the flying lap leave and arms the player's car");
    expect(logged("garage leave (drive out) of vehicle 7 starts from the pit exit through the game's flying lap leave"),
           "the conversion is logged");
    F::placing(at(SYS), 5, true);
    expect(get<float>(record(7) + sf::RS_START) == 0.93f && F::place_car == 7, "another car's placement is left alone");
    F::placing(at(SYS), 7, true);
    expect(get<float>(record(7) + sf::RS_START) == 0.035f && std::abs(get<float>(record(7) + sf::RS_END) - 0.075f) < 1e-5f &&
               F::place_car == SWOFTY_LIVE_NO_CAR,
           "the player's start moves to the end of the pitlane_exit_zone, keeping the rolling start's length");
    expect(
        logged("vehicle 7 starts past the pit exit at lap fraction 0.0350 (pitlane_exit_zone; the flying lap start was 0.9300)"),
        "the placement is logged");
    F::placing(at(SYS), 7, true);
    expect(get<float>(record(7) + sf::RS_START) == 0.035f, "a placement is used once");

    build_markup();
    put<uintptr_t>(LISTS + 11 * sf::MARKUP_LIST_STRIDE + sf::MARKUP_LIST_END, at(ITEMS));
    F::leave(sf::CMD_DRIVE_OUT_ALT, run);
    F::placing(at(SYS), 7, true);
    expect(run == sf::CMD_FADE_LEAVE && get<float>(record(7) + sf::RS_START) == 0.05f && logged("(plr_pit_trgr;"),
           "with no pitlane_exit_zone the plr_pit_trgr zone's end is used");

    build_markup();
    put<float>(record(7) + sf::RS_START, 0.98f);
    put<float>(record(7) + sf::RS_END, 0.01f);
    put<float>(ITEM + sf::ITEM_END, 0.995f);
    F::leave(sf::CMD_PROGRAMME, run);
    F::placing(at(SYS), 7, true);
    expect(run == sf::CMD_PROGRAMME && get<float>(record(7) + sf::RS_START) == 0.995f &&
               std::abs(get<float>(record(7) + sf::RS_END) - 0.025f) < 1e-5f,
           "a programme leave keeps its command and the start wraps past the line");

    build_markup();
    put<uintptr_t>(MARKUP_C + sf::CONTAINER_LISTS, 0);
    F::leave(sf::CMD_FADE_LEAVE, run);
    F::placing(at(SYS), 7, true);
    expect(get<float>(record(7) + sf::RS_START) == 0.93f && logged("the track has no pit exit zone that reads"),
           "without markup the game's flying lap start is kept");

    build_markup();
    leave_place = sf::Place::flying_lap;
    expect(F::leave(sf::CMD_DRIVE_OUT, run) && run == sf::CMD_FADE_LEAVE && F::place_car == SWOFTY_LIVE_NO_CAR,
           "flying_lap runs the drive-out as the flying lap leave without a move");
    F::placing(at(SYS), 7, true);
    expect(get<float>(record(7) + sf::RS_START) == 0.93f, "and the game's start stays");

    leave_place = sf::Place::pit_exit;
    type = 15;
    expect(F::leave(sf::CMD_DRIVE_OUT, run) && run == sf::CMD_DRIVE_OUT && F::place_car == SWOFTY_LIVE_NO_CAR &&
               logged("runs as pressed, not from the pit exit: the session is not practice or qualifying (session type 15)"),
           "a race session runs the press as it is");
    type = 9;
    expect(F::leave(sf::CMD_DRIVE_OUT, run) && run == sf::CMD_DRIVE_OUT, "one-shot qualifying runs it as it is");
    type = 5;
    expect(F::leave(sf::CMD_GO_TO_TRACK, run) && run == sf::CMD_GO_TO_TRACK && F::place_car == SWOFTY_LIVE_NO_CAR,
           "Go To Track is not placed");
    place_site = false;
    expect(F::leave(sf::CMD_DRIVE_OUT, run) && run == sf::CMD_DRIVE_OUT && logged("the rolling start wrap is off"),
           "without the rolling start wrap the drive-out stays a drive-out");
    place_site = true;
    player = -1;
    expect(F::leave(sf::CMD_DRIVE_OUT, run) && run == sf::CMD_DRIVE_OUT, "no player read: as pressed");
    player = 7;
    F::op_hold(1);
    expect(!F::leave(sf::CMD_DRIVE_OUT, run) && F::place_car == SWOFTY_LIVE_NO_CAR, "a refused press arms nothing");
    F::op_hold(0);

    expect(F::leave(sf::CMD_DRIVE_OUT, run) && F::place_car == 7, "armed again");
    frames(sf::PLACE_FRAMES);
    expect(F::place_car == SWOFTY_LIVE_NO_CAR && logged("expired before the game placed it"), "an unused start expires");
    F::leave(sf::CMD_DRIVE_OUT, run);
    red_flag_system = 0;
    F::frame();
    expect(F::place_car == SWOFTY_LIVE_NO_CAR, "the session end drops an armed start");
    red_flag_system = at(RFS);
    F::leave(sf::CMD_DRIVE_OUT, run);
    F::placing(at(SYS), 7, false);
    expect(F::place_car == SWOFTY_LIVE_NO_CAR && logged("starts without a placement"), "a start without placement drops it");
    leave_place = sf::Place::as_pressed;
    type = 10;
}

static size_t logged_times(const std::string &part)
{
    size_t n = 0;
    for (const std::string &l : logs)
        n += l.find(part) != std::string::npos;
    return n;
}

static void end_session()
{
    red_flag_system = 0;
    F::frame();
    red_flag_system = at(RFS);
    F::frame();
}

static void player_reads()
{
    build_world();
    build_markup();
    pit_state(7, 9);
    end_session();
    type = 1;
    uint32_t run = 0;
    leave_place = sf::Place::pit_exit;
    const struct {
        sf::LiveRead read;
        int32_t player;
        const char *why;
    } halves[] = {
        {sf::LiveRead::off, 7, "the live state is off, the telemetry feature is not on"},
        {sf::LiveRead::no_session, 7, "the live state has no session"},
        {sf::LiveRead::no_player_flag, 7, "the live session does not read the player"},
        {sf::LiveRead::no_player, -1, "the live session's player index is -1"},
        {sf::LiveRead::ok, -1, "the live session's player index is -1"},
        {sf::LiveRead::ok, 40, "the live session's player index is 40"},
    };
    for (const auto &h : halves) {
        live_read = h.read;
        player = h.player;
        logs.clear();
        expect(
            F::leave(sf::CMD_DRIVE_OUT, run) && run == sf::CMD_DRIVE_OUT && F::place_car == SWOFTY_LIVE_NO_CAR &&
                leave_car == SWOFTY_LIVE_NO_CAR &&
                logged(std::string("[pitlane] garage leave (drive out) runs as pressed, not from the pit exit: the player's car "
                                   "does not read: ") +
                       h.why + "; the garage cockpit gave no vehicle this session (session type 1)"),
            std::string("no cockpit car and ") + h.why + ": as pressed, and the line says which half failed");
    }

    live_read = sf::LiveRead::off;
    player = 7;
    logs.clear();
    expect(F::leave(sf::CMD_DRIVE_OUT, run, 7) && run == sf::CMD_FADE_LEAVE && F::place_car == 7 && leave_car == 7,
           "with the live state off the garage cockpit's car is the player's and starts from the pit exit");
    expect(
        logged("[pitlane] garage leave (drive out) of vehicle 7 starts from the pit exit through the game's flying lap "
               "leave (vehicle from the garage cockpit; pit status 9; the live state is off, the telemetry feature is not on)"),
        "the line names the cockpit, the pit status and the live state's answer");
    F::placing(at(SYS), 7, true);
    expect(get<float>(record(7) + sf::RS_START) == 0.035f && F::place_car == SWOFTY_LIVE_NO_CAR,
           "and the rolling start wrap moves it past the pit exit");

    for (uint32_t st : {0u, 8u, 10u, 11u, 12u, 13u}) {
        build_markup();
        pit_state(7, st);
        expect(F::leave(sf::CMD_DRIVE_OUT, run, 7) && run == sf::CMD_FADE_LEAVE && F::place_car == 7,
               "pit status " + std::to_string(st) + " is in the garage and placed");
        F::placing(at(SYS), 7, true);
    }
    for (uint32_t st : {1u, 2u, 4u, 14u}) {
        pit_state(7, st);
        logs.clear();
        expect(F::leave(sf::CMD_DRIVE_OUT, run, 7) && run == sf::CMD_DRIVE_OUT && F::place_car == SWOFTY_LIVE_NO_CAR &&
                   logged("runs as pressed, not from the pit exit: vehicle 7 is not in its garage (pit status " +
                          std::to_string(st) + ") (session type 1)"),
               "pit status " + std::to_string(st) + " is out of the garage: as pressed");
    }

    put<uintptr_t>(PIT + sf::PIT_RECORDS + 7 * sf::PIT_RECORD_STRIDE, 0);
    logs.clear();
    expect(F::leave(sf::CMD_DRIVE_OUT, run, 7) && run == sf::CMD_FADE_LEAVE && F::place_car == 7 &&
               logged("(vehicle from the garage cockpit; pit status unknown: vehicle 7 has no pit lane record; the live state "
                      "is off, the telemetry feature is not on)"),
           "a cockpit press whose pit lane record is missing is in its garage and placed");
    F::placing(at(SYS), 7, true);
    put<uintptr_t>(PIT + sf::PIT_RECORDS + 7 * sf::PIT_RECORD_STRIDE, at(PIT_RECS + 7 * 0x10));
    pit_state(7, 99);
    logs.clear();
    expect(F::leave(sf::CMD_DRIVE_OUT, run, 7) && F::place_car == 7 &&
               logged("pit status unknown: vehicle 7's pit state reads 99"),
           "a pit state out of range is unknown and placed");
    F::placing(at(SYS), 7, true);
    pit_system = 0;
    logs.clear();
    expect(F::leave(sf::CMD_DRIVE_OUT, run, 7) && F::place_car == 7 &&
               logged("pit status unknown: the pit lane system is not found"),
           "without the pit lane system the cockpit press is placed");
    F::placing(at(SYS), 7, true);
    pit_system = at(PIT);
    pit_state(7, 9);

    live_read = sf::LiveRead::ok;
    logs.clear();
    expect(F::leave(sf::CMD_DRIVE_OUT, run, 7) && F::place_car == 7 && logged("(vehicle from the garage cockpit; pit status 9)"),
           "a live session that agrees adds nothing to the line");
    F::placing(at(SYS), 7, true);
    player = 3;
    logs.clear();
    expect(F::leave(sf::CMD_DRIVE_OUT, run, 7) && F::place_car == 7 && leave_car == 7 &&
               logged("(vehicle from the garage cockpit; pit status 9; the live session reads vehicle 3)"),
           "the cockpit's car is the one the game sends, whatever the live session reads");
    F::placing(at(SYS), 7, true);
    player = 7;
    live_read = sf::LiveRead::off;

    handler_car = 5;
    logs.clear();
    expect(F::leave(sf::CMD_DRIVE_OUT, run, 7) && run == sf::CMD_DRIVE_OUT && F::place_car == SWOFTY_LIVE_NO_CAR &&
               logged("runs as pressed, not from the pit exit: it is not the player's car (the player's is vehicle 7, from the "
                      "garage cockpit) (session type 1)"),
           "another car is still refused");
    handler_car = SWOFTY_LIVE_NO_CAR;
    for (int32_t t : {9, 14, 15, 18}) {
        type = t;
        logs.clear();
        expect(F::leave(sf::CMD_DRIVE_OUT, run, 7) && run == sf::CMD_DRIVE_OUT && F::place_car == SWOFTY_LIVE_NO_CAR &&
                   logged("the session is not practice or qualifying (session type " + std::to_string(t) + ")"),
               "session type " + std::to_string(t) + " still runs the press as it is");
    }
    type = 1;
    expect(F::leave(sf::CMD_GO_TO_TRACK, run, 7) && run == sf::CMD_GO_TO_TRACK && F::place_car == SWOFTY_LIVE_NO_CAR,
           "Go To Track is still not placed");
    F::op_hold(1);
    expect(!F::leave(sf::CMD_DRIVE_OUT, run, 7) && leave_car == 7 && F::place_car == SWOFTY_LIVE_NO_CAR,
           "a held exit still refuses the cockpit's press");
    F::op_hold(0);

    logs.clear();
    expect(F::leave(sf::CMD_DRIVE_OUT, run, 0xff) && run == sf::CMD_FADE_LEAVE && F::place_car == 7 && leave_car == 7 &&
               logged("(vehicle from the garage cockpit earlier this session; pit status 9; the live state is off"),
           "a press whose cockpit byte reads none takes the cockpit's car seen earlier this session");
    F::placing(at(SYS), 7, true);

    pit_state(7, 1);
    type = 3;
    calls.clear();
    expect(F::op_return(7) == SWOFTY_ASSET_OK && calls.size() == 1 && calls[0].fn == RETURN_FN && calls[0].b == 7 &&
               calls[0].c == 1,
           "return_to_garage takes the cockpit's car seen earlier this session");
    calls.clear();
    expect(F::op_return(5) == SWOFTY_REFUSED && calls.empty() &&
               logged("vehicle 5 not sent: it is not the player's car (the player's is vehicle 7, from the garage cockpit "
                      "earlier this session)"),
           "and still refuses another car");

    end_session();
    logs.clear();
    calls.clear();
    expect(F::op_return(7) == SWOFTY_REFUSED && calls.empty() &&
               logged("vehicle 7 not sent: the player's car does not read: the live state is off, the telemetry feature is "
                      "not on; the garage cockpit gave no vehicle this session"),
           "the session end forgets the cockpit's car");
    expect(F::leave(0xe7cc3d84, run, 6) && run == 0xe7cc3d84, "a cockpit command that is not a leave runs");
    pit_state(6, 1);
    calls.clear();
    expect(F::op_return(6) == SWOFTY_ASSET_OK && calls.size() == 1 && calls[0].b == 6, "and gives the cockpit's car too");

    end_session();
    F::op_hold(1);
    logs.clear();
    frames(5);
    expect(logged_times("[pitlane] the player's car does not read: the live state is off, the telemetry feature is not on; "
                        "the garage cockpit gave no vehicle this session") == 1,
           "the frame's watchers log a player that does not read once");
    F::leave(0xe7cc3d84, run, 7);
    pit_state(7, 9);
    F::frame();
    calls.clear();
    pit_state(7, 14);
    F::frame();
    expect(calls.size() == 1 && calls[0].fn == RETURN_FN && calls[0].b == 7,
           "with the live state off the held exit sends the cockpit's car back once out");
    put<uintptr_t>(PIT + sf::PIT_RECORDS + 7 * sf::PIT_RECORD_STRIDE, 0);
    logs.clear();
    frames(5);
    expect(logged_times("[pitlane] the player's vehicle 7 (from the garage cockpit earlier this session) has no pit state: "
                        "vehicle 7 has no pit lane record") == 1,
           "a pit state that does not read is logged once with the car");
    F::op_hold(0);

    end_session();
    live_read = sf::LiveRead::ok;
    player = 7;
    leave_place = sf::Place::as_pressed;
    type = 10;
}

int main()
{
    install_env();
    expect(!F::open_banner && F::hold_yellow, "red_flag_deployed is off and the yellow hold on by default");
    red_flag();
    red_flag_hud();
    red_flag_hud_gone();
    garages();
    garage_refusals();
    exit_and_clock();
    corrections();
    leave_commands();
    charged_return();
    restrictions();
    placed_leaves();
    player_reads();
    printf("%s (%d failed)\n", fails ? "FAILED" : "passed", fails);
    return fails ? 1 : 0;
}
