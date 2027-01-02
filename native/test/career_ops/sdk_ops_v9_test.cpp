// The SDK's table version 9 operation (swofty/systems/career.hpp set_career_clock) against a stand-in
// SwoftyCareerOps table on the host.

#include <cstdio>

#include <swofty/systems/career.hpp>

using namespace swofty;

static int failures = 0;
#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c);                                                             \
            ++failures;                                                                                                          \
        }                                                                                                                        \
    } while (0)

static int g_calls = 0, g_start = 0;
static uint32_t g_flags = 0;

static int available() { return 1; }
static int set_career_clock(int32_t start, uint32_t flags)
{
    ++g_calls;
    g_start = start;
    g_flags = flags;
    return SWOFTY_ASSET_OK;
}

int main()
{
    static SwoftyCareerOps old{}, now{};
    old.version = 8;
    old.available = available;
    old.set_career_clock = set_career_clock;
    now = old;
    now.version = 9;

    career::detail::set_ops_table(&old);
    CHECK(career::set_career_clock(2008, false) == career::Result::unavailable && g_calls == 0);
    career::detail::set_ops_table(&now);
    CHECK(career::set_career_clock(2008, false) == career::Result::ok && g_start == 2008 && g_flags == 0);
    CHECK(career::set_career_clock(2010, true) == career::Result::ok && g_flags == SWOFTY_CLOCK_SINGLE_SEASON);
    career::detail::set_ops_table(nullptr);
    if (failures) {
        std::printf("sdk_ops_v9_test: %d failure(s)\n", failures);
        return 1;
    }
    std::printf("sdk_ops_v9_test: career clock: ok\n");
    return 0;
}
