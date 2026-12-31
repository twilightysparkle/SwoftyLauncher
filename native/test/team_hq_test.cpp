// Host-native unit test for the load-stall report's Team HQ scene section
// (native/src/core/diagnostics/team_hq_logic.hpp): a state that is not StateCareerHQWorld in Entering, the wait for the
// old scene, the HQ sub-task's unmet conditions, pending sub-tasks with what they wait for, all conditions met, unread
// memory, unresolved patterns, the scene manager's parts (busy, idle, broken vectors, null pointers, an unproven build)
// the long Entering lines, the front end cars (loading, not in the map, their request, their decals) and the game log
// lines kept for the two reports, and the pending scene change: its own reports, its summary line and the line when it gets
// through. Built and run by native/test/run_tests.sh team_hq.

#include "core/diagnostics/load_stall_logic.hpp"
#include "core/diagnostics/scene_change_logic.hpp"
#include "core/diagnostics/team_hq_cars_logic.hpp"
#include "core/diagnostics/team_hq_logic.hpp"
#include "gamelog/recent.hpp"
#include "gamelog/redact.hpp"

#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <vector>

namespace th = runtime::team_hq;
namespace ms = runtime::menu_scene;
namespace sl = runtime::session_loader;
namespace sc = runtime::scene_change;

static int g_fail;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

struct Mem {
    std::map<uint64_t, std::vector<uint8_t>> regions;

    void map(uint64_t a, size_t n) { regions[a] = std::vector<uint8_t>(n); }

    uint8_t *at(uint64_t a, size_t n)
    {
        auto it = regions.upper_bound(a);
        if (it == regions.begin())
            return nullptr;
        --it;
        if (a < it->first || a + n > it->first + it->second.size())
            return nullptr;
        return it->second.data() + (a - it->first);
    }

    template <class T> void put(uint64_t a, T v)
    {
        uint8_t *p = at(a, sizeof v);
        CHECK(p);
        if (p)
            std::memcpy(p, &v, sizeof v);
    }

    void text(uint64_t a, const char *s)
    {
        map(a, std::strlen(s) + 1);
        std::memcpy(at(a, 1), s, std::strlen(s));
    }

    bool operator()(uint64_t a, void *out, size_t n)
    {
        uint8_t *p = at(a, n);
        if (p)
            std::memcpy(out, p, n);
        return p != nullptr;
    }
};

constexpr uint64_t kNode = 0x10000, kManager = 0x20000, kSystem = 0x30000, kHq = 0x40000, kOther = 0x41000;
constexpr uint64_t kPendingVec = 0x50000, kActiveVec = 0x51000, kBlockVec = 0x52000;

static void vector_at(Mem &m, uint64_t field, uint64_t vec, const std::vector<uint64_t> &items)
{
    m.put<uint64_t>(kNode + field, vec);
    m.map(vec, 0x20);
    m.map(vec + 0x100, items.size() * 8 + 8);
    m.put<uint64_t>(vec + 8, vec + 0x100);
    m.put<uint64_t>(vec + 0x10, vec + 0x100 + items.size() * 8);
    for (size_t i = 0; i < items.size(); i++)
        m.put<uint64_t>(vec + 0x100 + i * 8, items[i]);
}

static Mem game()
{
    Mem m;
    m.map(kNode, 0x1000);
    m.map(kManager, 0x7200);
    m.map(kSystem, 0x1100);
    m.map(kHq, 0x200);
    m.map(kOther, 0x200);
    m.put<uint32_t>(kNode + th::kNodeHash, th::kState);
    m.put<uint32_t>(kNode + th::kStatus, th::kEntering);
    m.put<uint8_t>(kNode + th::kAdded, 1);
    m.put<uint32_t>(kNode + th::kPhase, 2);
    m.put<uint64_t>(kNode + th::kManager, kManager);
    m.put<uint64_t>(kManager + ms::kSystem, kSystem);
    m.put<uint8_t>(kSystem + ms::kScene, 4);
    m.put<uint8_t>(kSystem + ms::kSceneWanted, 4);
    m.put<uint8_t>(kSystem + ms::kCameras, 3);
    m.put<uint64_t>(kHq + th::kTaskName, 0x60000);
    m.text(0x60000, th::kHqTask);
    m.put<uint64_t>(kHq + th::kTaskSystem, kSystem);
    m.put<uint64_t>(kHq + th::kTaskManager, kManager);
    m.put<uint8_t>(kHq + th::kTaskSetup, 1);
    m.put<uint64_t>(kOther + th::kTaskName, 0x61000);
    m.text(0x61000, "FlowChangeSubTask");
    vector_at(m, th::kPending, kPendingVec, {});
    vector_at(m, th::kActive, kActiveVec, {kHq});
    vector_at(m, th::kBlockers, kBlockVec, {});
    return m;
}

constexpr uint64_t kBase = 0x140000000, kSize = 0x10000000;
constexpr uint64_t kOwner = 0x70000, kFadeObject = 0x71000, kDriverVec = 0x80000, kCarVec = 0x90000, kObjectVec = 0xc0000;
constexpr th::Image kImage{true, kBase, kSize};

static void vector_bounds(Mem &m, uint64_t field, uint64_t begin, uint64_t end)
{
    m.put<uint64_t>(kManager + field, begin);
    m.put<uint64_t>(kManager + field + 8, end);
}

static void part(Mem &m, uint64_t at, uint32_t state, uint32_t wanted)
{
    m.put<uint32_t>(at + th::kPartState, state);
    m.put<uint32_t>(at + th::kPartWanted, wanted);
}

static Mem pending()
{
    Mem m = game();
    m.put<uint32_t>(kNode + th::kPhase, 3);
    m.put<uint32_t>(kManager + ms::kChange, th::kPendingSwitch);
    m.put<uint64_t>(kManager + th::kFadeOwner, kOwner);
    m.map(kOwner, 0x800);
    m.put<uint64_t>(kOwner + th::kFade, kFadeObject);
    m.map(kFadeObject, 0x100);
    m.map(kDriverVec, 3 * th::kDriverStride);
    vector_bounds(m, th::kDrivers, kDriverVec, kDriverVec + 3 * th::kDriverStride);
    for (int i = 0; i < 3; i++) {
        part(m, kDriverVec + i * th::kDriverStride, 2, 0);
        m.put<uint64_t>(kDriverVec + i * th::kDriverStride, kBase + 0x57b6720);
        m.put<uint16_t>(kDriverVec + i * th::kDriverStride + th::kPartId, uint16_t(10 + i));
    }
    return m;
}

static std::string parts(Mem &m, th::Image image = kImage)
{
    static th::Snapshot s;
    th::capture(m, kNode, true, s, image);
    char out[8192];
    size_t n = th::text(s, 47000, nullptr, out, sizeof out);
    return std::string(out, n);
}

static bool ends(const std::string &s, const char *tail)
{
    return s.size() >= std::strlen(tail) && !s.compare(s.size() - std::strlen(tail), std::string::npos, tail);
}

static std::string report(Mem &m, bool worlds = true)
{
    static th::Snapshot s;
    th::capture(m, kNode, worlds, s);
    char out[8192];
    size_t n = th::text(s, 47000, nullptr, out, sizeof out);
    return std::string(out, n);
}

static bool has(const std::string &s, const char *part) { return s.find(part) != std::string::npos; }

constexpr uint64_t kScene = 0x1000000, kEntries = 0x1001000, kCarObject = 0x1002000, kSpawnSystem = 0x1003000,
                   kSpawnSlots = 0x1004000, kSpawnInfo = 0x1005000, kSpawnNode = 0x1006000, kRequest = 0x1010000;

static std::string cars_report(Mem &m, bool decals = true)
{
    static th::Cars cars;
    th::read_cars(m, kManager, decals, kImage, cars);
    std::vector<char> out(32768);
    size_t n = th::cars_text(cars, kImage, out.data(), out.size());
    return std::string(out.data(), n);
}

// Ten cars in the scene manager's vector: #0 loading with a request, #1 whose handle the scene does not hold, the rest
// unloaded.
static Mem with_cars()
{
    Mem m = game();
    m.map(kCarVec, 10 * th::kCarStride);
    vector_bounds(m, th::kCars, kCarVec, kCarVec + 10 * th::kCarStride);
    for (int i = 0; i < 2; i++) {
        uint64_t at = kCarVec + i * th::kCarStride;
        part(m, at, 1, 0);
        m.put<uint64_t>(at, kBase + 0x57b87f0);
        m.put<uint16_t>(at + th::kPartHandle, uint16_t(40 + i));
        m.put<uint64_t>(at + th::kPartScene, kScene);
        const uint64_t parameters[] = {0, 5, kRequest, 0x700000003, 0x0069726172726546, 0x626f42, 0xdead0008};
        for (size_t k = 0; k < sizeof parameters / sizeof *parameters; k++)
            m.put<uint64_t>(at + th::kPartParameters + k * 8, parameters[k]);
    }
    m.map(kScene, 0x1000);
    m.put<uint64_t>(kScene + th::kSceneCars, kEntries);
    m.put<uint64_t>(kScene + th::kSceneCarInfo, kEntries + 4 * th::kCarEntry);
    m.map(kEntries, 4 * th::kCarEntry + 4);
    m.put<uint16_t>(kEntries + th::kCarEntry, 41);
    m.put<uint16_t>(kEntries + 2 * th::kCarEntry, 40);
    m.put<uint64_t>(kEntries + 2 * th::kCarEntry + th::kCarEntryObject, kCarObject);
    m.put<uint8_t>(kEntries + 4 * th::kCarEntry + 2, 1);
    m.map(kCarObject, 0x100);
    m.put<uint8_t>(kCarObject + th::kCarLoad, 1);
    m.put<uint8_t>(kCarObject + th::kCarVehicle, 26);
    m.put<uint64_t>(kCarObject + th::kCarSystem, kSpawnSystem);
    m.map(kSpawnSystem, 0x100);
    m.put<uint64_t>(kSpawnSystem + sl::kSpawnMap.slots, kSpawnSlots);
    m.put<uint64_t>(kSpawnSystem + sl::kSpawnMap.info, kSpawnInfo);
    m.put<uint32_t>(kSpawnSystem + sl::kSpawnMap.inc, 1);
    m.map(kSpawnSlots, 0x40);
    m.map(kSpawnInfo, 0x40);
    m.put<uint8_t>(kSpawnInfo, 1);
    m.put<uint64_t>(kSpawnSlots, kSpawnNode);
    m.map(kSpawnNode, 0x40);
    m.put<uint32_t>(kSpawnNode + sl::kNodeId, 26);
    m.put<uint64_t>(kSpawnNode + sl::kNodeRequest, kRequest);
    m.map(kRequest, 0x6900);
    m.put<uint8_t>(kRequest, sl::kRequestGenerating);
    m.put<uint8_t>(kRequest + sl::kRequestWait, 1);
    return m;
}

static void front_end_cars()
{
    {
        Mem m = with_cars();
        std::string r = cars_report(m);
        CHECK(has(r, "10 in [+0x6fd8], the first 8 shown"));
        CHECK(has(r, "car #7: "));
        CHECK(!has(r, "car #8: "));
        CHECK(!has(r, "car part +0x1d0"));
        CHECK(has(r, "state 1 spawning, wanted 0 unloaded, class F1_25.exe+"));
        CHECK(has(r, ", handle 40\n      parameters +0xd0: 0 5 pointer 0x1010000 3,7 - - - 0\n"));
        CHECK(has(r, "load +0x94 1 loading, wanted +0x95 0 idle, vehicle id +0x96 26, spawning system +0x80 0x1003000"));
        CHECK(has(r, "vehicle request 0x1010000: state 4 Generating, +0x6868 1, decal service 0x0\n"));
        CHECK(has(r, "its handle is not in the scene's map"));
        CHECK(has(r, "no car (state 0 unloaded)"));
        CHECK(!has(r, "0x6981"));
        CHECK(has(cars_report(m, false), "state 4 Generating (its decal fields are not known for this build)"));
        m.put<uint32_t>(kSpawnNode + sl::kNodeId, 27);
        CHECK(has(cars_report(m), "vehicle request: not in the system's map"));
        m.regions.erase(kSpawnNode);
        CHECK(has(cars_report(m), "vehicle request: not readable"));
        m.put<uint8_t>(kCarObject + th::kCarVehicle, th::kNoVehicle);
        r = cars_report(m);
        CHECK(has(r, "vehicle id +0x96 none"));
        CHECK(!has(r, "vehicle request"));
        m.regions.erase(kCarObject);
        CHECK(has(cars_report(m), "its car object is not readable"));
    }
    {
        Mem m = with_cars();
        m.put<uint64_t>(kScene + th::kSceneCarInfo, kEntries + 5);
        CHECK(has(cars_report(m), "its car object is not readable"));
        vector_bounds(m, th::kCars, kCarVec, kCarVec + 5);
        CHECK(has(cars_report(m), "[+0x6fd8]: not readable"));
    }
    {
        Mem m = with_cars();
        m.put<uint8_t>(kCarVec + 0x6981, 0);
        m.put<uint8_t>(kCarObject + th::kCarLoad, 2);
        CHECK(has(cars_report(m), "load +0x94 2 loaded"));
        m.put<uint16_t>(kCarVec + th::kPartHandle, th::kNoHandle);
        std::string r = cars_report(m);
        CHECK(has(r, "handle 65535"));
        CHECK(has(r, "no car (handle 0xffff)"));
        CHECK(!has(r, "load +0x94"));
        m.put<uint16_t>(kCarVec + th::kPartHandle, 40);
        part(m, kCarVec, 0, 0);
        r = cars_report(m);
        CHECK(!has(r, "load +0x94"));
        part(m, kCarVec, 1, 0);
        m.put<uint16_t>(kCarVec + th::kPartHandle, 99);
        r = cars_report(m);
        CHECK(has(r, "its handle is not in the scene's map"));
        CHECK(!has(r, "load +0x94"));
    }
    {
        Mem m = with_cars();
        part(m, kManager + th::kCarPart, 1, 0);
        m.put<uint16_t>(kManager + th::kCarPart + th::kPartHandle, 40);
        m.put<uint64_t>(kManager + th::kCarPart + th::kPartScene, kScene);
        std::string r = cars_report(m);
        CHECK(has(r, "car part +0x1d0: "));
    }
    {
        static th::Cars cars;
        Mem m = with_cars();
        th::read_cars(m, kManager, true, th::Image{}, cars);
        CHECK(!cars.read && !cars.got);
    }
}

// A car whose request waits on a decal service with one decal: the service's state is named, its decals' ids are shown
// and the words of the decal object, which could spell what the player typed, are not.
static void front_end_car_decals()
{
    constexpr uint64_t kService = 0x1020000, kList = 0x1030000, kObject = 0x1031000;
    constexpr uint64_t kTyped = 0x6972617272654620;
    Mem m = with_cars();
    m.map(kService, 0x200);
    m.map(kList, sl::kDecalStride);
    m.map(kObject, sl::kDecalWords * 8);
    m.put<uint64_t>(kRequest + sl::kRequestService, kService);
    m.put<uint64_t>(kService + sl::kServiceDecalsBegin, kList);
    m.put<uint64_t>(kService + sl::kServiceDecalsEnd, kList + sl::kDecalStride);
    m.put<uint64_t>(kList, kObject);
    for (size_t k = 0; k < sl::kDecalWords; k++)
        m.put<uint64_t>(kObject + k * 8, kTyped);
    m.put<uint8_t>(kService + sl::kServiceState, 3);
    std::string r = cars_report(m);
    CHECK(has(r, "service state 3 eWaitForVehicleComponent"));
    CHECK(has(r, "      its decal service is waiting for the car's parts\n"));
    CHECK(has(r, "decal #0 object 0x1031000: set id "));
    CHECK(!has(r, "6972617272654620"));
    CHECK(!has(r, "69726172"));
    CHECK(!has(r, "Ferrar"));
    m.put<uint8_t>(kService + sl::kServiceState, 2);
    CHECK(has(cars_report(m), "      its decal service is loading stickers\n"));
    m.put<uint8_t>(kService + sl::kServiceState, 9);
    CHECK(!has(cars_report(m), "its decal service is"));
}

static const sc::Copy kCopy{kImage, true, true, true, true};

static const sc::Look &look(Mem &m, const sc::Copy &copy = kCopy)
{
    static sc::Look l;
    sc::read_look(m, kManager, copy, l, true);
    return l;
}

// A pending switch with a ready main scene and cars #0 and #1 spawning.
static Mem switching()
{
    Mem m = with_cars();
    m.put<uint64_t>(kManager + th::kMainPart, kBase + 0x57b8720);
    part(m, kManager + th::kMainPart, 2, 2);
    m.put<uint32_t>(kManager + ms::kChange, th::kPendingSwitch);
    return m;
}

static void cars_ready(Mem &m)
{
    part(m, kCarVec, 2, 2);
    part(m, kCarVec + th::kCarStride, 2, 2);
}

static sc::Result see(sc::Wait &w, Mem &m, uint64_t now) { return w.look(look(m), kCopy, "Team HQ", now); }

static void scene_report_after_early_warnings()
{
    namespace ls = runtime::load_stall;
    ls::Watch watch;
    watch.screen("loading", 1000);
    watch.flow(th::kState, ls::Entering, "StateCareerHQWorld", 2000);
    watch.game(ls::GameDeadlock, 17000, 0);
    CHECK(watch.poll(17000).report);
    CHECK(watch.poll(17000 + ls::kFollowUpMs).report);
    CHECK(!watch.poll(17000 + 10 * ls::kFollowUpMs).report);

    sc::Wait w;
    Mem m = switching();
    cars_ready(m);
    part(m, kManager + th::kMainPart, 1, 0);
    CHECK(see(w, m, 2000) == sc::Result::nothing);
    CHECK(see(w, m, 2000 + sc::kPendingMs) == sc::Result::report);
    CHECK(w.index() == 1);
    w.taken(32000);
    part(m, kManager + th::kMainPart, 2, 2);
    part(m, kCarVec, 1, 0);
    CHECK(see(w, m, 90000) == sc::Result::nothing);
    CHECK(see(w, m, 90000 + sc::kPendingMs - 1) == sc::Result::nothing);
    CHECK(see(w, m, 90000 + sc::kPendingMs) == sc::Result::report);
    CHECK(w.index() == 2);
    w.taken(120000);
    m.put<uint8_t>(kRequest, 3);
    CHECK(see(w, m, 500000) == sc::Result::nothing);
}

static void scene_change_that_passes()
{
    sc::Wait w;
    Mem m = switching();
    CHECK(see(w, m, 1000) == sc::Result::nothing);
    cars_ready(m);
    m.put<uint32_t>(kManager + ms::kChange, th::kIdle);
    CHECK(see(w, m, 20000) == sc::Result::nothing);

    m = switching();
    CHECK(see(w, m, 30000) == sc::Result::nothing);
    part(m, kCarVec, 2, 2);
    CHECK(see(w, m, 70000) == sc::Result::report);
    cars_ready(m);
    m.put<uint32_t>(kManager + ms::kChange, th::kFadeOut);
    see(w, m, 71000);
    m.put<uint32_t>(kManager + ms::kChange, th::kIdle);
    CHECK(see(w, m, 125000) == sc::Result::passed);
    char line[sc::kLineMax];
    w.passed_line(line, sizeof line, true);
    CHECK(std::string(line).starts_with("[stall] scene change still waiting after 95 s when the game was closed (Team HQ); "));
    w.passed_line(line, sizeof line, false);
    CHECK(std::string(line) == "[stall] scene change got through after 95 s (Team HQ); last not ready: car #1 (id 0) of "
                               "class F1_25.exe+0x57b87f0");
    CHECK(see(w, m, 126000) == sc::Result::nothing);
}

static void scene_change_unreadable()
{
    sc::Wait w;
    Mem m = switching();
    CHECK(see(w, m, 1000) == sc::Result::nothing);
    Mem broken = game();
    broken.regions.erase(kManager);
    CHECK(see(w, broken, 20000) == sc::Result::nothing);
    Mem odd = switching();
    odd.put<uint64_t>(kManager + th::kMainPart, 0x1234);
    CHECK(!look(odd).read);
    odd = switching();
    odd.put<uint32_t>(kManager + ms::kChange, 9);
    CHECK(!look(odd).read);
    m.regions.erase(kCarObject);
    m.regions.erase(kScene);
    CHECK(see(w, m, 1000 + sc::kPendingMs) == sc::Result::report);
    char line[sc::kLineMax];
    CHECK(sc::summary(look(m), "Team HQ", sc::Missing{}, 30000, line, sizeof line));
    CHECK(has(line, "Team HQ waits for car #0 (id 0): state 1 spawning, wanted 0 unloaded (2 object(s) not ready) after 30 s"));
    m.regions.erase(kCarVec);
    CHECK(look(m).unread == 10);
    CHECK(sc::summary(look(m), "Team HQ", sc::Missing{}, 0, line, sizeof line));
    CHECK(has(line, "waits for something not readable: every object read is ready (change 3 ePendingSwitch)"));
}

static void scene_change_bake()
{
    constexpr uint64_t kService = 0x1020000, kList = 0x1030000, kComponent = 0x1050000, kPieces = 0x1051000;
    Mem m = switching();
    m.map(kService, 0x200);
    m.map(kList, 0x100);
    m.map(kComponent, 0x200);
    m.map(kPieces, 0x80);
    m.put<uint64_t>(kRequest + sl::kRequestService, kService);
    m.put<uint8_t>(kService + sl::kServiceState, sc::kStateBake);
    m.put<uint64_t>(kService + sl::kServiceDecalsBegin, kList);
    m.put<uint64_t>(kService + sl::kServiceDecalsEnd, kList);
    m.put<uint64_t>(kService + sc::kServiceComponent, kComponent);
    m.put<uint8_t>(kComponent + sc::kComponentReady, 1);
    m.put<uint64_t>(kComponent + sc::kPendingBegin, kPieces);
    m.put<uint64_t>(kComponent + sc::kPendingBegin + 8, kPieces + 2 * sc::kPendingStride);
    m.put<uint8_t>(kPieces + sc::kPieceFlag, 1);
    char line[sc::kLineMax];
    CHECK(sc::summary(look(m), "Team HQ", sc::Missing{}, 0, line, sizeof line));
    CHECK(has(line, "its decal service is baking the stickers, 2 piece(s) still pending"));
    std::vector<char> out(32768);
    std::string r(out.data(), sc::text(look(m), kCopy, out.data(), out.size()));
    CHECK(has(r, "ready +0x1a9 1, changed +0x1a8 0, pending +0x190: 2"));
    CHECK(has(r, "piece #0: flag +0x18 1, object 0x0"));
    m.regions.erase(kComponent);
    CHECK(sc::summary(look(m), "Team HQ", sc::Missing{}, 0, line, sizeof line));
    CHECK(has(line, "baking the stickers ("));
}

static void scene_change_text()
{
    sc::Missing missing;
    missing.line("[game] WARN (warn): Asset group not found NE_ENOENT. (requested-path=\"asset_groups/a_p_da.assetgroup\").");
    missing.line("[game] WARN (warn): Asset group not found NE_ENOENT. (requested-path=\"asset_groups/a_p_da.assetgroup\").");
    missing.line("[game] WARN (warn): Asset group not found NE_ENOENT. (requested-path=\"\").");
    missing.line("[game] WARN (warn): Asset group not found NE_ENOENT. (requested-path=\"C:\\Users\\Some One\").");
    missing.line("[game] WARN (warn): Asset group not found NE_ENOENT. (requested-path=\"cut off");
    missing.line("[loader] Asset group not found (requested-path=\"b\")");
    CHECK(missing.got == 2 && !missing.more);
    missing.line("[game] Asset group not found (requested-path=\"c\")");
    missing.line("[game] Asset group not found (requested-path=\"d\")");
    CHECK(missing.got == sc::kMissingPaths && missing.more);

    Mem m = switching();
    char line[sc::kLineMax];
    CHECK(sc::summary(look(m), "Team HQ", missing, 0, line, sizeof line));
    CHECK(has(line, "Team HQ waits for car #0 (id 0): its vehicle request is in state 4 Generating (2 object(s) not ready); "
                    "asset groups not found: asset_groups/a_p_da.assetgroup, (an empty path), c and more"));
    sc::Missing busy;
    busy.busy = true;
    CHECK(sc::summary(look(m), "Team HQ", busy, 0, line, sizeof line) && has(line, "asset groups not found: busy"));

    std::vector<char> out(32768);
    constexpr uint64_t kName = 0x1040000;
    m.text(kName, "podium_cam");
    m.put<uint64_t>(kManager + sc::kCamera, kName);
    std::string r(out.data(), sc::text(look(m), kCopy, out.data(), out.size()));
    CHECK(has(r, "pending camera change +0x71b8: \"podium_cam\" (does not hold the change)"));
    CHECK(has(r, "objects not ready: 2\n"));
    CHECK(has(r, "    car #1 (id 0): "));
    sc::Copy no_camera = kCopy;
    no_camera.camera = false;
    r.assign(out.data(), sc::text(look(m, no_camera), no_camera, out.data(), out.size()));
    CHECK(has(r, "pending camera change +0x71b8: not available on this copy"));
    const sc::Copy unproven{};
    r.assign(out.data(), sc::text(look(m, unproven), unproven, out.data(), out.size()));
    CHECK(has(r, "  not available on this copy\n"));
    CHECK(!has(r, "car #"));
    m.put<uint32_t>(kManager + ms::kChange, th::kIdle);
    CHECK(!sc::summary(look(m), "Team HQ", missing, 0, line, sizeof line));
    CHECK(!line[0]);
}

static void scene_change_bake_job()
{
    constexpr uint64_t kService = 0x1020000, kList = 0x1030000, kComponent = 0x1050000, kBaker = 0x1052000, kJob = 0x1053000;
    static const sc::Copy copy{kImage, true, true, true, true, true};
    Mem m = switching();
    m.map(kService, 0x200);
    m.map(kList, 0x100);
    m.map(kComponent, 0x200);
    m.map(kBaker, 0x40);
    m.map(kJob, 0x40);
    m.put<uint64_t>(kRequest + sl::kRequestService, kService);
    m.put<uint8_t>(kService + sl::kServiceState, sc::kStateBake);
    m.put<uint64_t>(kService + sl::kServiceDecalsBegin, kList);
    m.put<uint64_t>(kService + sl::kServiceDecalsEnd, kList);
    m.put<uint64_t>(kService + sc::kServiceComponent, kComponent);
    m.put<uint8_t>(kComponent + sc::kComponentReady, 1);
    m.put<uint8_t>(kComponent + sc::kComponentChanged, 1);
    m.put<uint8_t>(kComponent + sc::kComponentVehicle, 34);
    m.put<uint32_t>(kComponent + sc::kComponentFlags, 4);
    m.put<uint64_t>(kComponent + sc::kComponentBaker, kBaker);
    m.put<uint64_t>(kBaker + sc::kBakerJob, kJob);
    m.put<uint64_t>(kJob + sc::kJobDone, 2);
    m.put<uint32_t>(kJob + sc::kJobTotal, 5);
    m.put<uint8_t>(kJob + sc::kJobState, 1);
    m.put<uint32_t>(kJob + sc::kJobError, 0x10);
    static sc::Look l;
    sc::read_look(m, kManager, copy, l);
    sc::add_counts(l, [](uint32_t vehicle, uint32_t &skipped, uint32_t &errors) {
        skipped = vehicle == 34 ? 3 : 0;
        errors = 1;
        return true;
    });
    std::vector<char> out(32768);
    std::string r(out.data(), sc::text(l, copy, out.data(), out.size()));
    CHECK(has(r, "pending +0x190: 0, vehicle +0x81 34, request +0x1d4 0, +0x1d5 0, +0x1d0 0x4, job [[+0xe8]+8] 0x1053000: "
                 "+0x20 2, +0x3c 5, +0x38 1, +0x18 0, +0x1c 0x10, log lines since the game started: Bake skipped 3, "
                 "getLastError 1\n"));
    r.assign(out.data(), sc::text(look(m), kCopy, out.data(), out.size()));
    CHECK(has(r, "pending +0x190: 0\n"));

    {
        sc::Copy live = copy;
        live.live = true;
        size_t results = 0;
        auto counted = [&](uint64_t a, void *to, size_t n) {
            results += a == kJob + sc::kJobPolled;
            return m(a, to, n);
        };
        static sc::Look polled;
        sc::read_look(counted, kManager, live, polled);
        CHECK(polled.bake[0].read && !results);
        sc::read_look(counted, kManager, live, polled, true);
        CHECK(results == 1);
    }

    {
        constexpr uint64_t kFence = 0x1054000;
        sc::Copy ticket = copy;
        ticket.ticket = true;
        m.map(kFence, 0x40);
        m.put<uint64_t>(kJob, kFence);
        m.put<uint64_t>(kFence, kImage.base + 0x100);
        m.put<uint64_t>(kComponent + sc::kComponentFence, kFence);
        m.put<uint64_t>(kFence + sc::kFenceEvent, 0x44);
        sc::read_look(m, kManager, ticket, l);
        sc::add_events(l, [](uint64_t handle) { return handle == 0x44 ? sc::event_code(false, false) : -1; });
        r.assign(out.data(), sc::text(l, ticket, out.data(), out.size()));
        CHECK(has(r, "bake job owner: baker 0x1052000, +0x0 pointer 0x1054000 (F1_25.exe+0x100)"));
        CHECK(has(r, "bake completion [component+0x1b0]: 0x1054000, event 0x44 (manual reset) not signalled"));
        CHECK(!has(r, "not available on this build"));
        sc::add_events(l, [](uint64_t) { return sc::event_code(true, true); });
        r.assign(out.data(), sc::text(l, ticket, out.data(), out.size()));
        CHECK(has(r, "event 0x44 (auto reset) signalled"));
        sc::Copy unmatched = copy;
        unmatched.ticket_unmatched = true;
        r.assign(out.data(), sc::text(l, unmatched, out.data(), out.size()));
        CHECK(has(r, "bake job owner and completion: not available on this build"));
        m.put<uint64_t>(kComponent + sc::kComponentFence, 0xdead0000);
        sc::read_look(m, kManager, ticket, l);
        r.assign(out.data(), sc::text(l, ticket, out.data(), out.size()));
        CHECK(has(r, "bake completion [component+0x1b0]: not readable"));
    }

    sc::Wait w;
    auto at = [&](uint64_t now) {
        sc::read_look(m, kManager, copy, l);
        return w.look(l, copy, "Team HQ", now);
    };
    CHECK(at(1000) == sc::Result::nothing);
    CHECK(at(1000 + sc::kPendingMs) == sc::Result::report);
    w.taken(1000 + sc::kPendingMs);
    CHECK(at(1000 + sc::kPendingMs + sc::kGapMs - 1) == sc::Result::nothing);
    CHECK(at(1000 + sc::kPendingMs + sc::kGapMs) == sc::Result::report);
    w.taken(1000 + sc::kPendingMs + sc::kGapMs);
    CHECK(at(1000 + sc::kPendingMs + 3 * sc::kGapMs) == sc::Result::nothing);

    m.put<uint64_t>(kBaker + sc::kBakerJob, 0);
    sc::read_look(m, kManager, copy, l);
    r.assign(out.data(), sc::text(l, copy, out.data(), out.size()));
    CHECK(has(r, "job [[+0xe8]+8] none\n"));
    m.put<uint64_t>(kBaker + sc::kBakerJob, 0x9999000);
    sc::read_look(m, kManager, copy, l);
    r.assign(out.data(), sc::text(l, copy, out.data(), out.size()));
    CHECK(has(r, "job [[+0xe8]+8] 0x9999000 not readable\n"));

    namespace gr = gamelog::recent;
    CHECK(gr::bake_line(0, "vehicle %d: - Bake skipped - No baking resources") == gr::BakeLine::skipped);
    CHECK(gr::bake_line(0, "Vehicle %d: vehicle decal bake - getLastError() is %s") == gr::BakeLine::error);
    CHECK(gr::bake_line(1, "vehicle %d: - Bake skipped - No baking resources") == gr::BakeLine::none);
    CHECK(gr::bake_line(0, "Bake skipped") == gr::BakeLine::none);
    static gr::BakeCounts counts;
    counts.note(gr::BakeLine::skipped, 34);
    counts.note(gr::BakeLine::skipped, 34);
    counts.note(gr::BakeLine::error, 34);
    counts.note(gr::BakeLine::error, -1);
    uint32_t skipped = 0, errors = 0;
    CHECK(counts.get(34, skipped, errors) && skipped == 2 && errors == 1);
    CHECK(!counts.get(256, skipped, errors));
}

static void game_log_lines()
{
    namespace gr = gamelog::recent;
    CHECK(gr::channel("CUSTOMISATION_DECALS") == 0 && gr::channel("FRONTEND_SCENE_CAR_MANAGER") == 2 &&
          gr::channel("GAME") == -1);
    static gr::Ring ring;
    static const char formats[2][8] = {"a %d", "b %d"};
    auto add = [&](int channel, const char *format, uint64_t now, const char *text) {
        if (char *to = ring.add(channel, format, now))
            std::snprintf(to, gr::TEXT, "%s", text);
        ring.settle();
    };
    add(0, formats[0], 1000, "car 26");
    add(0, formats[0], 1200, "car 27");
    add(0, formats[0], 1500, "car 31");
    add(1, formats[1], 2000, "second");
    static char out[16384];
    std::string r(out, ring.write(out, sizeof out, 3000));
    CHECK(has(r, "last 2 of 2 entries, 0 over the rate limit"));
    CHECK(has(r, "  1.5 s ago CUSTOMISATION_DECALS: car 26\n      x3, latest: car 31\n"
                 "  1.0 s ago VEHICLE_SPAWNING_SYSTEM: second\n"));
    static const char many[gr::PER_SECOND + 5] = {};
    for (uint32_t i = 0; i < gr::PER_SECOND + 5; i++)
        add(0, many + i, 5000, "flood");
    r.assign(out, ring.write(out, sizeof out, 5000));
    CHECK(has(r, "last 64 of 102 entries, 5 over the rate limit"));
    CHECK(!has(r, "car 26"));
    CHECK(has(r, "state changes (last 0 of 0)\n"));
    CHECK(ring.write_steps(out, sizeof out, 5000) == 0);
    static const char step[] = "vehicle %d, list %I64d, changing state from %s to %s";
    add(0, step, 5000, "vehicle 34 to eGenerateBake");
    add(0, step, 5000, "vehicle 35 to eGenerateBake");
    for (uint32_t i = 0; i < gr::PER_SECOND; i++)
        add(0, many + i, 7000, "flood");
    r.assign(out, ring.write(out, sizeof out, 7000));
    CHECK(has(r, "state changes (last 2 of 2)\n"
                 "  2.0 s ago CUSTOMISATION_DECALS: vehicle 34 to eGenerateBake\n"
                 "  2.0 s ago CUSTOMISATION_DECALS: vehicle 35 to eGenerateBake\n"));
    add(0, step, 7100, "vehicle 35 to eGenerateBake");
    add(0, step, 7200, "vehicle 35 to eGenerateBake");
    r.assign(out, ring.write_steps(out, sizeof out, 7200));
    CHECK(r == std::string(gr::STEPS_TITLE) + "\n  state changes (last 2 of 2)\n"
                                              "  2.2 s ago CUSTOMISATION_DECALS: vehicle 34 to eGenerateBake\n"
                                              "  0.0 s ago CUSTOMISATION_DECALS: vehicle 35 to eGenerateBake\n"
                                              "      x3\n");
    for (size_t i = 0; i < gr::STEPS; i++)
        add(0, step, 8000, i % 2 ? "later" : "after");
    r.assign(out, ring.write(out, sizeof out, 8000));
    CHECK(has(r, "state changes (last 48 of 50)\n"));
    CHECK(!has(r, "vehicle 34"));
    CHECK(ring.write_steps(out, 32, 8000) == 31);
    CHECK(ring.write_steps(out, 0, 8000) == 0);
    CHECK(ring.write(out, 32, 5000) == 31);
    CHECK(ring.write(out, 0, 5000) == 0);
}

static std::string redacted(const char *format, const std::vector<uint64_t> &args)
{
    static const char *const kOwn = "Loading";
    size_t at = 0;
    char out[192];
    gamelog::redact::line(
        out, sizeof out, format, [&](gamelog::redact::Arg) { return at < args.size() ? args[at++] : 0; },
        [](uint64_t p) { return p == 1 ? kOwn : nullptr; });
    return out;
}

static void redacted_lines()
{
    double half = 0.5;
    uint64_t bits = 0;
    std::memcpy(&bits, &half, sizeof bits);
    CHECK(redacted("car %d of %u: %s", {uint64_t(uint32_t(-2)), 6, 1}) == "car -2 of 6: Loading");
    CHECK(redacted("team '%s' livery %-4s| %ls", {2, 3, 1}) == "team '(text)' livery (text)| (text)");
    CHECK(redacted("%s %.3s %hs", {0, 1, 1}) == "(null) Loa Loading");
    CHECK(redacted("%03d %llx %I64u %zu %08X", {7, 0x123456789a, 0x100000000, 9, 255}) == "007 123456789a 4294967296 9 000000FF");
    CHECK(redacted("%*d|%.*f|%.2f", {4, 7, 1, bits, bits}) == "   7|0.5|0.50");
    CHECK(redacted("100%% %c %p\n", {'x', 0xbeef}) == "100% x 0xbeef ");
    CHECK(redacted("a %n b", {1}) == "a ...");
    CHECK(redacted("tail %", {}) == "tail ...");
}

// A car in eWaitForVehicleComponent: its decals, each of the four things the state waits for, and the piece that is one of
// its decals.
static void scene_change_part_wait()
{
    constexpr uint64_t kService = 0x1020000, kList = 0x1030000, kObject = 0x1031000, kComponent = 0x1050000, kPieces = 0x1051000,
                       kBodies = 0x1060000, kOwnerOf = 0x1061000, kBodyMap = 0x1062000, kSlots = 0x1063000, kEntry = 0x1064000,
                       kNamesAt = 0x1065000, kTable = 0x1066000, kNameRows = 0x1067000, kName = 0x1068000;
    constexpr uint32_t kId = 77;
    Mem m = switching();
    m.map(kService, 0x200);
    m.map(kList, sl::kDecalStride);
    m.map(kObject, sl::kDecalWords * 8);
    m.map(kComponent, 0x200);
    m.map(kPieces, sc::kPendingStride);
    m.map(kBodies, 0x40);
    m.map(kOwnerOf, 0x40);
    m.map(kBodyMap, 0x40);
    m.map(kSlots, 16 + 2);
    m.map(kEntry, 16);
    m.map(kNamesAt, 8);
    m.map(kTable, 0x40);
    m.map(kNameRows, 2 * 16);
    m.map(kName, 0x20);
    m.put<uint64_t>(kRequest + sl::kRequestService, kService);
    m.put<uint8_t>(kService + sl::kServiceState, sc::kStatePart);
    m.put<uint16_t>(kService + sl::kServiceLivery, 230);
    m.put<uint64_t>(kService + sl::kServiceDecalsBegin, kList);
    m.put<uint64_t>(kService + sl::kServiceDecalsEnd, kList + sl::kDecalStride);
    m.put<uint64_t>(kList, kObject);
    m.put<uint16_t>(kObject + sl::kDecalSet, 774);
    m.put<uint32_t>(kObject + sl::kDecalArea, 23);
    m.put<uint64_t>(kService + sc::kServiceComponent, kComponent);
    m.put<uint64_t>(kComponent + sc::kPendingBegin, kPieces);
    m.put<uint64_t>(kComponent + sc::kPendingBegin + 8, kPieces + sc::kPendingStride);
    m.put<uint64_t>(kPieces + sc::kPieceObject, kObject);
    m.put<uint64_t>(kService + sc::kServiceBodies, kBodies);
    m.put<uint64_t>(kBodies + sc::kBodiesOwner, kOwnerOf);
    m.put<uint64_t>(kOwnerOf + sc::kBodiesMap, kBodyMap);
    m.put<uint64_t>(kBodyMap + sc::kMapBegin, kSlots);
    m.put<uint64_t>(kBodyMap + sc::kMapInfo, kSlots + 16);
    m.put<uint8_t>(kSlots + 17, 1);
    m.put<uint64_t>(kSlots + 8, kEntry);
    m.put<uint32_t>(kEntry, kId);
    m.put<uint64_t>(kEntry + 8, kObject);
    m.put<uint64_t>(kNamesAt, kTable);
    m.put<uint64_t>(kTable + sc::kNamesBegin, kNameRows);
    m.put<uint64_t>(kTable + sc::kNamesEnd, kNameRows + 2 * 16);
    m.put<uint32_t>(kNameRows + 16, sc::name_hash("body"));
    m.put<uint64_t>(kNameRows + 16 + 8, kName);
    m.put<uint32_t>(kName + 8, kId);
    std::memcpy(m.at(kName + 12, 5), "body", 5);
    sc::Copy copy = kCopy;
    copy.parts = true;
    copy.names = kNamesAt;
    std::vector<char> out(32768);
    auto text = [&](const sc::Copy &c) { return std::string(out.data(), sc::text(look(m, c), c, out.data(), out.size())); };
    // A poll reads none of the extra things: not the component, the body lookup or the name table.
    size_t extra = 0;
    auto polled = [&](uint64_t a, void *to, size_t n) {
        extra +=
            (a >= kComponent && a < kName + 0x20) || a == kService + sc::kServiceComponent || a == kService + sc::kServiceBodies;
        return m(a, to, n);
    };
    static sc::Look poll;
    sc::read_look(polled, kManager, copy, poll);
    // Both cars are busy; only the first has a request, and the poll did reach its decal service.
    CHECK(poll.cars_got == 2);
    CHECK(poll.cars[0].decal.service_read && poll.cars[0].decal.state == sc::kStatePart);
    CHECK(!poll.bake[0].read && !poll.bake[1].read);
    CHECK(!extra);
    sc::read_look(polled, kManager, copy, poll, true);
    CHECK(poll.bake[0].read && extra);
    std::string r = text(copy);
    CHECK(has(r, "livery id 230, decals as set:area: 774:23\n"));
    CHECK(has(r, "decal component found: yes; ready +0x1a9: no; no pending piece or changed flag: no; "
                 "\"body\" entry resolves: yes\n"));
    CHECK(has(r, ", decal #0 (set:area 774:23)"));
    m.put<uint8_t>(kComponent + sc::kComponentReady, 1);
    m.put<uint64_t>(kComponent + sc::kPendingBegin + 8, kPieces);
    m.put<uint64_t>(kEntry + 8, 0);
    r = text(copy);
    CHECK(has(r, "ready +0x1a9: yes; no pending piece or changed flag: yes; \"body\" entry resolves: no\n"));
    CHECK(has(r, "material '(not read)', handle +0x1e8 0x"));
    m.put<uint64_t>(kService + sc::kServiceBodies, 0xdead0000);
    CHECK(has(text(copy), "\"body\" entry resolves: not read\n"));
    m.put<uint64_t>(kService + sc::kServiceComponent, 0);
    CHECK(has(text(copy), "found: no; ready +0x1a9: not read; no pending piece or changed flag: not read;"));
    CHECK(has(text(kCopy), "found: not read; ready +0x1a9: not read"));
}

// The bake's result where it is now is shown only behind the proven poll callback, and unreadable is not zero.
static void scene_change_live_result()
{
    constexpr uint64_t kLea = 0x2000000, kThunk = 0x2000100, kBody = 0x2000200, kJob = 0x1053000, kResult = 0x1054000;
    Mem m;
    m.map(kLea, 7);
    m.map(kThunk, 5);
    m.map(kBody, 34);
    const uint8_t lea[] = {0x48, 0x8d, 0x05};
    std::memcpy(m.at(kLea, 3), lea, 3);
    m.put<int32_t>(kLea + 3, int32_t(kThunk - (kLea + 7)));
    m.put<uint8_t>(kThunk, 0xe9);
    m.put<int32_t>(kThunk + 1, int32_t(kBody - (kThunk + 5)));
    const uint8_t code[34] = {0x48, 0x83, 0xec, 0x28, 0x48, 0x8b, 0x41, 0x10, 0xc5, 0xf8, 0x10, 0x00,
                              0xc5, 0xf8, 0x11, 0x41, 0x18, 0x48, 0x8b, 0x41, 0x20, 0x8b, 0x51, 0x3c,
                              0x48, 0x39, 0xd0, 0x75, 0x44, 0x44, 0x0f, 0xb6, 0x41, 0x39};
    std::memcpy(m.at(kBody, 34), code, 34);
    CHECK(sc::poll_proven(m, kLea));
    m.put<uint8_t>(kBody + 16, 0x19);
    CHECK(!sc::poll_proven(m, kLea));

    m.map(kJob, 0x40);
    m.map(kResult, 16);
    m.put<uint64_t>(kJob + sc::kJobResult, kResult);
    m.put<uint8_t>(kJob + sc::kJobPolled, 1);
    m.put<uint64_t>(kResult + 8, 1);
    sc::Job j;
    j.wanted = j.read = true;
    j.at = kJob;
    char out[256];
    sc::read_live(m, j);
    {
        runtime::stall_order::Out o(out, sizeof out);
        sc::live_detail(o, j);
        CHECK(has(std::string(out, o.size()), "bake result now [job+0x10]: done 0, error 0x0, submission 1; poll +0x39: 1\n"));
    }
    m.put<uint64_t>(kJob + sc::kJobResult, 0xdead0000);
    sc::read_live(m, j);
    runtime::stall_order::Out o(out, sizeof out);
    sc::live_detail(o, j);
    CHECK(has(std::string(out, o.size()), "bake result now [job+0x10]: not read; poll +0x39: 1\n"));
}

int main()
{
    front_end_cars();
    front_end_car_decals();
    scene_change_part_wait();
    scene_change_live_result();
    scene_report_after_early_warnings();
    scene_change_that_passes();
    scene_change_unreadable();
    scene_change_text();
    scene_change_bake();
    scene_change_bake_job();
    game_log_lines();
    redacted_lines();
    {
        Mem m = game();
        m.put<uint32_t>(kNode + th::kStatus, 2);
        static th::Snapshot s;
        th::capture(m, kNode, true, s);
        CHECK(!s.read);
    }
    {
        Mem m = game();
        m.put<uint32_t>(kManager + th::kScreen + th::kScreenSecond, 1);
        m.put<uint8_t>(kSystem + ms::kScene, 3);
        std::string r = report(m);
        CHECK(has(r, "Entering for 47 s"));
        CHECK(has(r, "sub-task phase +0xc18: 2 (3) UNMET"));
        CHECK(has(r, "active sub-tasks: 1\n    TeamHQSceneSystemSubTask\n"));
        CHECK(has(r, "states +0xb0 0, +0xb4 1 (each 0 or 2) UNMET"));
        CHECK(has(r, "scene +0x1048 3 (4) UNMET"));
        CHECK(has(r, "unmet: the screen component is in states 0 and 1; the scene is at step 3 wanted 4, not 4;"));
        CHECK(has(r, "scene worlds: 0"));
        CHECK(has(report(m, false), "scene worlds: not read"));
    }
    {
        Mem m = game();
        m.put<uint8_t>(kNode + th::kAdded, 0);
        std::string r = report(m);
        CHECK(has(r, "added +0xcb8: 0 (1) UNMET"));
        CHECK(has(r, "unmet: the old front end scene is not gone (step 4 wanted 4);"));
        CHECK(!has(r, "needs all of"));
    }
    {
        Mem m = game();
        vector_at(m, th::kPending, kPendingVec, {kHq});
        vector_at(m, th::kActive, kActiveVec, {});
        vector_at(m, th::kBlockers, kBlockVec, {kHq, kOther});
        std::string r = report(m);
        CHECK(has(r, "pending sub-tasks: 1\n    TeamHQSceneSystemSubTask, waits for FlowChangeSubTask\n"));
        CHECK(has(r, "unmet: TeamHQSceneSystemSubTask is still pending;"));
    }
    {
        Mem m = game();
        std::string r = report(m);
        CHECK(has(r, "unmet: the sub-task phase is 2, and nothing read here says why"));
        m.put<uint32_t>(kNode + th::kPhase, 3);
        CHECK(has(report(m), "unmet: none of the conditions read here"));
    }
    {
        Mem m = game();
        m.put<uint32_t>(kNode + th::kPhase, 3);
        m.put<uint32_t>(kManager + ms::kChange, 1);
        m.put<uint8_t>(kSystem + ms::kScene, 3);
        std::string r = report(m);
        CHECK(has(r, "scene +0x1048 3 (4) UNMET"));
        CHECK(has(r, "unmet: the scene manager's change is 1;\n"));
    }
    {
        Mem m = game();
        m.regions.erase(kNode);
        CHECK(has(report(m), "the state is not readable"));
    }
    {
        Mem m = game();
        m.regions.erase(kSystem);
        std::string r = report(m);
        CHECK(has(r, "its scene system: not readable"));
        CHECK(has(r, "scene worlds: not read"));
        CHECK(has(r, "unmet: the sub-task phase is 2"));
        m.put<uint8_t>(kNode + th::kAdded, 0);
        CHECK(has(report(m), "old scene: not readable"));
    }
    {
        Mem m = game();
        m.regions[kHq].resize(th::kTaskName + 8);
        std::string r = report(m);
        CHECK(has(r, "its flags +0x170 and +0x171: not readable"));
        CHECK(has(r, "its scene system: not readable"));
        m.regions.erase(kHq);
        r = report(m);
        CHECK(has(r, "(no name)"));
        CHECK(has(r, "TeamHQSceneSystemSubTask: in neither list"));
    }
    {
        static th::Snapshot s;
        char out[512];
        size_t n = th::text(s, 31000, "x matched 0 time(s) on this build", out, sizeof out);
        CHECK(has(std::string(out, n), "not read: x matched 0 time(s) on this build"));
        CHECK(th::text(s, 31000, nullptr, out, 16) == 15);
    }
    {
        Mem m = pending();
        std::string r = parts(m);
        CHECK(has(r, "transition state +0x20: 3 ePendingSwitch\n"));
        CHECK(has(r, "fade required +0x78: 0\n"));
        CHECK(has(r, "pending cutscene +0x71a0: 0\n"));
        CHECK(has(r, "fade state: 0\n"));
        CHECK(has(r, "drivers [+0x6fb8]: 3, 0 busy\n"));
        CHECK(has(r, "cars [+0x6fd8]: 0, 0 busy\n"));
        CHECK(!has(r, " BUSY"));
        CHECK(ends(r, "waiting on: the manager's update: no part is busy, so one update would leave ePendingSwitch.\n"));
        part(m, kDriverVec + th::kDriverStride, 1, 0);
        r = parts(m);
        CHECK(has(r, "3, 1 busy\n      #1: id 11, state 1 spawning, wanted 0 unloaded, class F1_25.exe+0x57b6720 BUSY\n"));
        CHECK(ends(r, "waiting on: part #1 of the drivers (id 11, state 1 spawning, wanted 0 unloaded, class "
                      "F1_25.exe+0x57b6720).\n"));
        part(m, kManager + th::kMainPart, 2, 3);
        r = parts(m);
        CHECK(has(r, "main scene +0x130/+0x134: state 2 spawned, wanted 3 despawning, class not in the game image BUSY\n"));
        CHECK(has(r, "waiting on: the main scene part (state 2 spawned"));
    }
    {
        Mem m = pending();
        vector_bounds(m, th::kDrivers, kDriverVec, kDriverVec + 5);
        std::string r = parts(m);
        CHECK(has(r, "drivers [+0x6fb8]: bounds are broken or over the limit"));
        CHECK(ends(r, "waiting on: not known: no part read here is busy, and the drivers could not be read.\n"));
        vector_bounds(m, th::kDrivers, kDriverVec, kDriverVec - th::kDriverStride);
        CHECK(has(parts(m), "drivers [+0x6fb8]: bounds are broken"));
        vector_bounds(m, th::kDrivers, kDriverVec, kDriverVec + (th::kMaxParts + 1) * th::kDriverStride);
        CHECK(has(parts(m), "drivers [+0x6fb8]: bounds are broken"));
        vector_bounds(m, th::kDrivers, 0, th::kDriverStride);
        CHECK(has(parts(m), "drivers [+0x6fb8]: bounds are broken"));
        vector_bounds(m, th::kDrivers, 0xdead0000, 0xdead0000 + 2 * th::kDriverStride);
        CHECK(has(parts(m), "drivers [+0x6fb8]: 2, 0 busy, 2 not readable"));
    }
    {
        Mem m = pending();
        m.map(kCarVec, 6 * th::kCarStride);
        vector_bounds(m, th::kCars, kCarVec, kCarVec + 6 * th::kCarStride);
        for (int i = 0; i < 6; i++)
            part(m, kCarVec + i * th::kCarStride, 0, 1);
        m.map(kObjectVec, th::kObjectStride);
        vector_bounds(m, th::kObjects, kObjectVec, kObjectVec + th::kObjectStride);
        part(m, kObjectVec, 3, 0);
        std::string r = parts(m);
        CHECK(has(r, "cars [+0x6fd8]: 6, 6 busy"));
        CHECK(has(r, "(2 more busy)"));
        CHECK(has(r, "waiting on: part #0 of the objects (id 0, state 3 despawning"));
    }
    {
        Mem m = pending();
        m.put<uint64_t>(kManager + th::kFadeOwner, 0);
        CHECK(has(parts(m), "fade state: not readable"));
        m.put<uint32_t>(kManager + ms::kChange, th::kFadeOut);
        CHECK(ends(parts(m), "waiting on: not known, the fade state is not readable.\n"));
        m.put<uint64_t>(kManager + th::kFadeOwner, kOwner);
        m.put<uint32_t>(kFadeObject + th::kFadeState, th::kFadingOut);
        CHECK(ends(parts(m), "waiting on: the fade out to finish (fade state 1).\n"));
        m.put<uint32_t>(kManager + ms::kChange, th::kFadeIn);
        CHECK(ends(parts(m), "waiting on: the manager's update: no fade in is running, so one update would end eFadeIn.\n"));
        m.put<uint64_t>(kOwner + th::kFade, 0);
        CHECK(has(parts(m), "fade state: no fade object"));
        m.put<uint32_t>(kManager + ms::kChange, 9);
        CHECK(ends(parts(m), "waiting on: not known, 9 is not a transition state.\n"));
        m.put<uint32_t>(kManager + ms::kChange, th::kIdle);
        CHECK(ends(parts(m), "waiting on: nothing in the scene manager, its transition state is eIdle.\n"));
    }
    {
        Mem m = pending();
        std::string r = parts(m, {});
        CHECK(has(r, "its parts: not known for this build"));
        CHECK(!has(r, "drivers [+0x6fb8]"));
        CHECK(ends(r, "waiting on: not known, the manager's parts are not known for this build.\n"));
        m.put<uint64_t>(kNode + th::kManager, 0);
        r = parts(m);
        CHECK(has(r, "transition state +0x20: not readable"));
        CHECK(ends(r, "waiting on: not known, the scene manager is not readable.\n"));
    }
    {
        th::Waits w;
        char line[192];
        CHECK(!w.flow(1, th::kEntering, "StateFrontend", "Entering", 0, false, line, sizeof line));
        CHECK(!w.due(100000, line, sizeof line));
        CHECK(!w.flow(2, th::kEntering, "StateCareerHQWorld", "Entering", 1000, false, line, sizeof line));
        CHECK(!w.due(31000, line, sizeof line));
        CHECK(w.due(32000, line, sizeof line));
        CHECK(std::string(line) == "[stall] StateCareerHQWorld has been Entering for 31 s");
        CHECK(!w.due(40000, line, sizeof line));
        CHECK(w.flow(2, 2, "StateCareerHQWorld", "Updating", 43500, false, line, sizeof line));
        CHECK(std::string(line) == "[stall] StateCareerHQWorld got through after 42.5 s (Entering, then Updating)");
        CHECK(!w.flow(2, th::kEntering, "StateCareerHQWorld", "Entering", 50000, false, line, sizeof line));
        CHECK(!w.flow(2, 2, "StateCareerHQWorld", "Updating", 51000, false, line, sizeof line));
        for (bool closed : {false, true}) { // a told wait that ends without getting through
            CHECK(!w.flow(2, th::kEntering, "StateCareerHQWorld", "Entering", 60000, false, line, sizeof line));
            CHECK(w.due(91000, line, sizeof line));
            CHECK(w.flow(2, 3, "StateCareerHQWorld", "Exiting", 92000, closed, line, sizeof line));
            CHECK(std::string(line) ==
                  (closed ? "[stall] StateCareerHQWorld still waiting after 32.0 s when the game was closed (Entering, then "
                            "Exiting)"
                          : "[stall] StateCareerHQWorld left Entering for Exiting after 32.0 s"));
        }
    }
    if (g_fail)
        return 1;
    std::printf("team_hq: ok\n");
    return 0;
}
