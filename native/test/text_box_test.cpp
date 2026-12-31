// Host-native unit test for swofty::ask_text's logic (native/src/core/frontend/popup/text_box_logic.hpp): what of a
// string is kept, and when a request opens, submits and cancels. Built and run by native/test/run_tests.sh text_box.

#include "core/frontend/popup/text_box_logic.hpp"
#include "core/hud/text_entry.hpp"

#include <cstdio>
#include <string>

namespace tb = frontend::popup::text_box;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static void test_clean()
{
    expect(tb::limit(0) == 64 && tb::limit(65) == 64 && tb::limit(14) == 14, "the cap is 64 characters");
    expect(tb::clean("Jos\xc3\xa9 \xe9\x88\xb4\xf0\x9f\x8f\x81", 64) == "Jos\xc3\xa9 \xe9\x88\xb4\xf0\x9f\x8f\x81",
           "UTF-8 is kept");
    expect(tb::clean("a\tb\r\nc\x7f\x1b\xc2\x85\xe2\x80\xa8"
                     "d",
                     64) == "abcd",
           "control characters and separators are removed");
    expect(tb::clean("a\nb\r", 64, true) == "a\nb", "a message keeps its line breaks");
    expect(tb::clean("a\xc0\xaf\xed\xa0\x80\xf4\x90\x80\x80\x80\xc3"
                     "b",
                     64) == "ab",
           "bytes that are not UTF-8 are left out");
    expect(tb::clean("ab\xc3\xa9"
                     "cd",
                     3) == "ab\xc3\xa9",
           "the limit counts characters, not bytes");
    expect(tb::clean("a\x01\x02"
                     "bc",
                     2) == "ab",
           "what is removed does not count");
}

static void test_next()
{
    uint64_t gone = 0;
    tb::Seen s;
    expect(tb::next(tb::Phase::queued, s, gone) == tb::Next::wait, "no focus, no box");
    s.focused = true;
    expect(tb::next(tb::Phase::queued, s, gone) == tb::Next::open, "it opens with focus");
    s.in_session = true;
    expect(tb::next(tb::Phase::queued, s, gone) == tb::Next::cancel, "a session cancels a waiting request");
    expect(tb::next(tb::Phase::open, s, gone) == tb::Next::cancel, "a session closes an open box");
    s = {};
    s.listed = true;
    s.now = 500000;
    expect(tb::next(tb::Phase::open, s, gone) == tb::Next::wait, "no timeout and no focus needed once open");
    s.answered = s.accepted = true;
    expect(tb::next(tb::Phase::open, s, gone) == tb::Next::submit, "OK submits");
    s.accepted = false;
    expect(tb::next(tb::Phase::open, s, gone) == tb::Next::cancel, "another answer cancels");
    s = {};
    s.now = 1000;
    expect(tb::next(tb::Phase::open, s, gone) == tb::Next::wait, "a missing box waits for its answer");
    s.now = 1000 + tb::GONE_MS - 1;
    expect(tb::next(tb::Phase::open, s, gone) == tb::Next::wait, "still waiting");
    s.answered = s.accepted = true;
    expect(tb::next(tb::Phase::open, s, gone) == tb::Next::submit, "a late answer still counts");
    s.answered = s.accepted = false;
    s.now = 1000 + tb::GONE_MS;
    expect(tb::next(tb::Phase::open, s, gone) == tb::Next::cancel, "a box that stays gone is cancelled");
    s.listed = true;
    expect(tb::next(tb::Phase::open, s, gone) == tb::Next::wait && !gone, "a box that is back starts over");
}

static void test_hotkeys()
{
    hud::text_entry::State st;
    st.keep(1000);
    expect(st.active(1001), "hotkeys are held while the box is open");
    st.end();
    expect(!st.active(1001), "and free once it is over");
}

int main()
{
    test_clean();
    test_next();
    test_hotkeys();
    if (failed)
        std::printf("%d failed\n", failed);
    return failed ? 1 : 0;
}
