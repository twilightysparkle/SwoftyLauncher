#include "core/render/d3d12/refused_resize_logic.hpp"

#include <array>
#include <cstdio>

namespace rr = render::refused_resize;

static int failures;

static void check(bool ok, const char *what)
{
    printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    failures += !ok;
}

int main()
{
    rr::Budget budget;
    check(budget.take() == 1 && budget.take() == 2 && budget.take() == 3, "the first three refusals get lines");
    check(budget.take() == 0 && budget.take() == 0, "later refusals get none");

    int depth = 0;
    {
        rr::Outermost outer(depth);
        check(outer.is(), "a resize called by the game is the outer one");
        {
            rr::Outermost inner(depth);
            check(!inner.is(), "a resize inside another one is not");
        }
        check(outer.is(), "the outer one still is after the inner one ended");
    }
    check(depth == 0, "no resize is left open");

    check(rr::shape_text({3, 3440, 1440, 24, 0x842}) == "3 buffer(s), 3440x1440, format 24, flags 0x842", "shape text");
    check(rr::references_text(std::array<long, 3>{0, 2, rr::UNREADABLE}) == "0: 0, 1: 2, 2: unreadable", "references text");
    check(rr::references_text({}) == "none read", "no buffers read");
    return failures != 0;
}
