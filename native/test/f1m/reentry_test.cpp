// Host unit test of the hook re-entry cut (native/f1m/common/reentry.h): a hook chain that loops back into a detour
// (two hookers on one function, each holding the other's jump as its original) is cut at REENTRY_LIMIT levels and
// unwinds, instead of running until the thread's stack is gone.
#include "reentry.h"

#include <cstring>
#include <string>

#include "check.hpp"

using check::expect;

namespace {

struct LoopTag;
struct OtherTag;

int reports = 0;
std::string reported_hook;
int reported_limit = 0;

void report(const char *hook, int limit)
{
    reports++;
    reported_hook = hook;
    reported_limit = limit;
}

int deepest = 0;
int post_work = 0;

int detour_a();

int detour_b() { return detour_a(); }

int detour_a()
{
    f1m::Reentry in(f1m::ReentryDepth<LoopTag>::value);
    if (f1m::reentry_cut(in, "loop", report))
        return 0;
    if (in.level() > deepest)
        deepest = in.level();
    int r = detour_b();
    if (in.outermost())
        post_work++;
    return r;
}

int nest(int levels)
{
    f1m::Reentry in(f1m::ReentryDepth<OtherTag>::value);
    if (f1m::reentry_cut(in, "other", report))
        return -1;
    return levels > 1 ? nest(levels - 1) : in.level();
}

}

int main()
{
    expect(f1m::ReentryDepth<LoopTag>::value == 0, "a thread starts at depth 0");
    int r = detour_a();
    expect(r == 0, "the looping chain answers empty once it is cut");
    expect(deepest == f1m::REENTRY_LIMIT, "the loop ran exactly REENTRY_LIMIT levels before the cut");
    expect(f1m::ReentryDepth<LoopTag>::value == 0, "the depth is back to 0 after the unwind");
    expect(post_work == 1, "only the outermost level runs the work after the original");
    expect(reports == 1 && reported_hook == "loop" && reported_limit == f1m::REENTRY_LIMIT,
           "the cut is reported once, with the hook and the limit");

    r = detour_a();
    expect(reports == 2, "a second looping call reports again (the caller caps how many lines it logs)");
    expect(f1m::ReentryDepth<LoopTag>::value == 0, "the depth is back to 0 after a second unwind");

    expect(nest(f1m::REENTRY_LIMIT) == f1m::REENTRY_LIMIT, "legitimate nesting up to the limit is never cut");
    expect(reports == 2, "and is not reported");
    expect(f1m::ReentryDepth<OtherTag>::value == 0, "another hook's depth is separate and back to 0");
    expect(nest(f1m::REENTRY_LIMIT + 5) == -1, "nesting past the limit is cut");
    expect(f1m::ReentryDepth<OtherTag>::value == 0, "and unwinds to 0");

    f1m::Reentry first(f1m::ReentryDepth<OtherTag>::value);
    expect(first.outermost() && !first.tripped() && first.level() == 1, "the first entry is the outermost and not cut");
    return check::fails ? 1 : 0;
}
