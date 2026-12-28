// Host-native unit test for the Share Car Setup choice (native/src/core/frontend/share_setup_logic.hpp): which commands
// are the row's, and that only a saved yes shares. Built and run by native/test/run_tests.sh share_setup.

#include "core/frontend/share_setup_logic.hpp"

#include <cstdio>

static int failures;

static void check(bool ok, const char *what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    failures += ok ? 0 : 1;
}

namespace ss = frontend::share_setup;
using frontend::name_hash::djb2;

int main()
{
    check(ss::command(djb2("share_setup_refresh")) == ss::Command::refresh, "share_setup_refresh publishes the choice");
    check(ss::command(djb2("share_setup_toggle")) == ss::Command::toggle, "share_setup_toggle changes the choice");
    for (const char *stock : {"select_pressed", "back_pressed", "equal_performance_toggle"})
        check(ss::command(djb2(stock)) == ss::Command::other, stock);
    check(ss::command(0) == ss::Command::other, "no command");

    check(ss::from_text(ss::to_text(true)), "a saved yes shares");
    check(!ss::from_text(ss::to_text(false)), "a saved no keeps the setup private");
    check(ss::from_text("yes\r\n"), "a line end doesn't matter");
    for (const char *text : {"", "\n", "y", "yes please", "YES", "1", "true"})
        check(!ss::from_text(text), "anything else keeps the setup private");

    check(std::string_view(ss::lines_of(true).title) == "Share Car Setup: Yes", "the row says yes");
    check(std::string_view(ss::lines_of(false).title) == "Share Car Setup: No", "the row says no");

    printf("%d failure(s)\n", failures);
    return failures ? 1 : 0;
}
