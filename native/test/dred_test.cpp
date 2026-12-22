// Host-native unit test for the core's DRED crash data (native/src/core/diagnostics/crash/dred_logic.hpp): when DRED is switched
// on, which register values mean a removed GPU, the breadcrumb window and the wording of the report lines.
// Built and run by native/test/run_tests.sh dred.

#include "core/diagnostics/crash/dred_logic.hpp"

#include <cstdio>
#include <string>
#include <vector>

namespace dr = runtime::dred;

static int g_fail;

struct Files {
    bool flag = false, flag_stuck = false, writable = true, readable = true;
    std::string checked, newest, report = "exception at 887a0006";
    int writes = 0;

    bool take_flag(bool &cleared)
    {
        bool had = flag;
        if (had && flag_stuck)
            cleared = false;
        else
            flag = false;
        return had;
    }
    std::string read_checked() { return readable ? checked : std::string(); }
    void write_checked(const std::string &text)
    {
        writes++;
        if (writable)
            checked = text;
    }
    std::string newest_name() { return newest; }
    std::string read_report() { return report; }
};

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            g_fail++;                                                                                                            \
        }                                                                                                                        \
    } while (0)

int main()
{
    CHECK(dr::decide(nullptr, false).on);
    CHECK(dr::decide("", false).on);
    CHECK(dr::decide(nullptr, true).on);
    CHECK(dr::decide("", true).on);
    CHECK(dr::decide("1", false).on);
    CHECK(dr::decide("1", true).on);
    CHECK(!dr::decide("0", true).on);
    CHECK(!dr::decide("0", false).on);
    CHECK(dr::decide("10", false).on);
    CHECK(std::string(dr::decide("0", true).why) == "SWOFTY_DRED=0");
    CHECK(std::string(dr::decide(nullptr, false).why).find("on by default") != std::string::npos);

    CHECK(dr::is_removal_hresult(0x887a0001));
    CHECK(dr::is_removal_hresult(0x887a0005));
    CHECK(dr::is_removal_hresult(0xffffffff887a0007ull));
    CHECK(!dr::is_removal_hresult(0x887a0002));
    CHECK(!dr::is_removal_hresult(0x1000887a0005ull));
    CHECK(!dr::is_removal_hresult(0));

    CHECK(std::string(dr::op_name(3)) == "DRAWINSTANCED");
    CHECK(std::string(dr::op_name(15)) == "RESOURCEBARRIER");
    CHECK(std::string(dr::op_name(0x2c)) == "RESOLVEENCODEROUTPUTMETADATA");
    CHECK(std::string(dr::op_name(0x2d)) == "UNKNOWN_OP");
    CHECK(std::string(dr::allocation_type_name(0x22)) == "RESOURCE");
    CHECK(std::string(dr::allocation_type_name(0x99)) == "OTHER");

    auto w = dr::op_window(10, 4);
    CHECK(w.from == 0 && w.to == 10);
    w = dr::op_window(500, 300);
    CHECK(w.to - w.from == dr::kMaxOps && w.from <= 300 && w.to > 300);
    w = dr::op_window(500, 500);
    CHECK(w.to == 500 && w.to - w.from <= dr::kMaxOps);
    w = dr::op_window(500, 0);
    CHECK(w.from == 0 && w.to == dr::kMaxOps);
    w = dr::op_window(5, 99);
    CHECK(w.from == 0 && w.to == 5);

    CHECK(dr::node_incomplete(10, 9));
    CHECK(!dr::node_incomplete(10, 10));

    std::string l = dr::op_line(3, 4, 3);
    CHECK(l.find("DRAWINSTANCED") != std::string::npos && l.find("done") != std::string::npos);
    CHECK(l.find("last completed") != std::string::npos);
    l = dr::op_line(4, 4, 6);
    CHECK(l.find("DISPATCH") != std::string::npos && l.find("todo") != std::string::npos);
    CHECK(l.find("first not completed") != std::string::npos);
    CHECK(dr::op_line(1, 4, 6).find("<-") == std::string::npos);

    std::string h = dr::node_header(2, "gfx list", "", 10, 4);
    CHECK(h.find("gfx list") != std::string::npos && h.find("(unnamed)") != std::string::npos);
    CHECK(h.find("4 of 10") != std::string::npos && h.find("NOT FINISHED") != std::string::npos);
    CHECK(dr::node_header(0, nullptr, nullptr, 3, 3).find("NOT FINISHED") == std::string::npos);
    CHECK(h.find("(0x") == std::string::npos);
    CHECK(
        dr::node_header(1, "NeGfx2::createBLAS", "Graphics", 17, 7, 0x2a40f0ull).find("NeGfx2::createBLAS (0x2a40f0) on queue") !=
        std::string::npos);

    CHECK(dr::allocation_line("heap_a", 0x22, 0).find("RESOURCE") != std::string::npos);
    CHECK(dr::allocation_line("heap_a", 0x22, 0).find(" at ") == std::string::npos);
    CHECK(dr::allocation_line("", 0x19, 0x1234).find("(unnamed)") != std::string::npos);
    CHECK(dr::allocation_line("", 0x19, 0x1234).find("at 0x1234") != std::string::npos);
    CHECK(dr::page_fault_line(0xdeadbeef000ull).find("0xdeadbeef000") != std::string::npos);

    CHECK(!dr::debug_requested(nullptr));
    CHECK(!dr::debug_requested(""));
    CHECK(dr::debug_requested("1"));
    CHECK(!dr::debug_requested("0"));
    CHECK(!dr::debug_requested("11"));
    CHECK(dr::is_error_severity(0) && dr::is_error_severity(1));
    CHECK(!dr::is_error_severity(2) && !dr::is_error_severity(3) && !dr::is_error_severity(4));
    dr::DebugBudget budget;
    CHECK(!budget.take(2));
    CHECK(budget.taken == 0);
    for (int i = 0; i < dr::kMaxDebugMessages; i++)
        CHECK(budget.take(i % 2));
    CHECK(!budget.take(1));
    CHECK(!budget.take(0));
    CHECK(budget.taken == dr::kMaxDebugMessages);
    std::string line = dr::debug_line(3, 1, 9, 1234, "bad call\r\n");
    CHECK(line == "[d3d-debug] #3 ERROR EXECUTION id=1234: bad call");
    CHECK(dr::debug_line(1, 0, 99, 7, nullptr).find("CORRUPTION UNKNOWN_CATEGORY id=7") != std::string::npos);
    CHECK(dr::debug_missing_note(dr::kSdkLayersMissing).find("0x887a002d") != std::string::npos);
    CHECK(dr::debug_missing_note(0).find("Graphics Tools") != std::string::npos);
    CHECK(dr::report_shows_removal("rbp 0x00000000887A0001 rdi 0x887a0005"));
    CHECK(dr::report_shows_removal("rdi=0x887a0020"));
    CHECK(dr::report_shows_removal("GetDeviceRemovedReason 0x887a002b"));
    CHECK(dr::is_removal_hresult(0x887a002b));
    CHECK(dr::is_removal_hresult(0xffffffff887a002bull));
    CHECK(std::string(dr::removal_name(0x887a002b)) == "DXGI_ERROR_ACCESS_DENIED");
    CHECK(!dr::is_removal_hresult(dr::kSdkLayersMissing));
    CHECK(!dr::report_shows_removal("rdi=0x887a002d"));
    CHECK(!dr::report_shows_removal("rdi=0x887a0002 rax=0x1"));
    CHECK(!dr::report_shows_removal("Ne_FatalAbort only"));
    CHECK(dr::report_shows_removal("#1 Ne_FatalAbort\n#2 Render_Check_GfxResult+0x40"));
    CHECK(!dr::report_shows_removal("#1 Render_Check_GfxResult+0x40"));
    CHECK(dr::log_shows_removal("[game] error: The GPU was removed (reason)"));
    CHECK(!dr::log_shows_removal("fine"));

    std::vector<std::string> names{"crash-20261101-101010.txt", "crash-20261101-101010-2.txt", "crash-20261031-235959.txt",
                                   "crash-20261101-101010.dmp", "loader.log"};
    CHECK(dr::newest_report(names) == "crash-20261101-101010-2.txt");
    CHECK(dr::newest_report({}).empty());
    CHECK(dr::newest_report({"loader.log"}).empty());

    CHECK(dr::should_arm_from("", "crash-a.txt", "rdi=0x887a0005"));
    CHECK(!dr::should_arm_from("crash-a.txt", "crash-a.txt", "rdi=0x887a0005"));
    CHECK(!dr::should_arm_from("", "", "rdi=0x887a0005"));
    CHECK(!dr::should_arm_from("crash-a.txt", "crash-b.txt", "access violation"));
    CHECK(dr::should_arm_from("crash-a.txt", "crash-b.txt", "the GPU was removed"));

    CHECK(dr::state_dir(L"C:\\Users\\a\\AppData\\Local") == L"C:\\Users\\a\\AppData\\Local\\Swofty\\state\\");
    CHECK(dr::state_dir(L"").empty());
    auto dirs = dr::marker_dirs(L"G:\\game\\swofty\\", L"C:\\L");
    CHECK(dirs.size() == 2 && dirs[0] == L"G:\\game\\swofty\\" && dirs[1] == L"C:\\L\\Swofty\\state\\");
    CHECK(dr::marker_dirs(L"G:\\x\\", L"").size() == 1);
    CHECK(dr::write_first(dirs, [](const std::wstring &) { return true; }) == 0);
    CHECK(dr::write_first(dirs, [&](const std::wstring &d) { return d == dirs[1]; }) == 1);
    CHECK(dr::write_first(dirs, [](const std::wstring &) { return false; }) == -1);

    const uint32_t ops[] = {15, 8, 15, 31, 15, 31, 15, 31, 15, 31, 15, 15};
    auto st = dr::build_stop(ops, 12, 9, 0x83e897e0);
    CHECK(st.list == 0x83e897e0 && st.nth == 4 && st.of == 4);
    st = dr::build_stop(ops, 12, 3, 0xa);
    CHECK(st.nth == 1 && st.of == 4);
    CHECK(dr::build_stop(ops, 12, 8, 0xa).nth == 0);
    CHECK(dr::build_stop(ops, 12, 12, 0xa).nth == 0);
    CHECK(dr::build_stop<uint32_t>(nullptr, 12, 3, 0xa).nth == 0);

    dr::BuildStops stops;
    stops.add(dr::build_stop(ops, 12, 9, 0x83e897e0));
    stops.add(dr::build_stop(ops, 12, 9, 0x83e897e0));
    stops.add(dr::build_stop(ops, 12, 8, 0xa));
    stops.add(dr::build_stop(ops, 12, 3, 0xa));
    CHECK(stops.all().size() == 2 && stops.all()[0].list == 0x83e897e0 && stops.all()[1].nth == 1);
    stops.clear();
    CHECK(stops.all().empty());

    Files clean;
    CHECK(!dr::prior_removal_from(clean).removed);
    Files flagged;
    flagged.flag = true;
    auto prior = dr::prior_removal_from(flagged);
    CHECK(prior.removed && prior.once && std::string(prior.how) == "dred.flag");
    CHECK(!dr::prior_removal_from(flagged).removed);
    Files stuck;
    stuck.flag = stuck.flag_stuck = true;
    for (int launch = 0; launch < 2; launch++) {
        prior = dr::prior_removal_from(stuck);
        CHECK(prior.removed && !prior.once);
    }
    Files crashed;
    crashed.newest = "crash-20261222-100000.txt";
    prior = dr::prior_removal_from(crashed);
    CHECK(prior.removed && prior.once && std::string(prior.how) == "the newest crash report");
    CHECK(!dr::prior_removal_from(crashed).removed && crashed.writes == 1);
    Files unwritable;
    unwritable.newest = "crash-20261222-100000.txt";
    unwritable.writable = false;
    prior = dr::prior_removal_from(unwritable);
    CHECK(prior.removed && !prior.once);
    Files unreadable = crashed;
    unreadable.readable = false;
    prior = dr::prior_removal_from(unreadable);
    CHECK(prior.removed && !prior.once);
    Files other;
    other.newest = "crash-20261222-100000.txt";
    other.report = "an access violation";
    CHECK(!dr::prior_removal_from(other).removed && other.writes == 1);

    if (!g_fail)
        std::printf("dred test passed\n");
    return g_fail ? 1 : 0;
}
