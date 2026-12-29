// The references the core takes on a swapchain to ask Streamline for its native interface are all given back: the count
// is the same before and after, whatever the Streamline behind the call adds.

#include "core/render/d3d12/native_ref_logic.hpp"

#include <cstdio>
#include <initializer_list>

static int failures;

#define CHECK(cond)                                                                                                              \
    do {                                                                                                                         \
        if (!(cond)) {                                                                                                           \
            printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #cond);                                                                \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

namespace nr = render::d3d12::native_ref;

struct Chain {
    unsigned long count = 1;
    unsigned long AddRef() { return ++count; }
    unsigned long Release() { return --count; }
};

struct Streamline {
    Chain *native;
    bool adds = true;
    int result = 0;
    int calls = 0;
    int operator()(void *, void **out)
    {
        calls++;
        *out = native;
        if (native && adds)
            native->AddRef();
        return result;
    }
};

static bool ok(int result) { return result == 0; }

static nr::Seen ask(Chain &proxy, Streamline &sl, int &used)
{
    return nr::with_native(&proxy, [&](void *p, void **out) { return sl(p, out); }, ok, [&](void *) { used++; });
}

int main()
{
    for (bool adds : {true, false}) {
        for (bool proxied : {true, false}) {
            Chain chain, native;
            native.count = 3;
            Chain &back = proxied ? native : chain;
            const unsigned long held = back.count;
            Streamline sl{&back, adds};
            int used = 0;
            // Present after Present until the queue is known.
            for (int i = 0; i < 5; i++) {
                nr::Seen s = ask(chain, sl, used);
                CHECK(chain.count == 1);
                CHECK(native.count == 3);
                CHECK(s.before == 1 && s.after == 1);
                CHECK(s.left == held);
                CHECK(s.released == (adds ? 2u : 0u));
            }
            CHECK(used == 5);
        }
    }
    {
        Chain chain;
        Streamline sl{&chain, true, 7};
        int used = 0;
        nr::Seen s = ask(chain, sl, used);
        CHECK(chain.count == 1 && s.released == 2 && !used);
    }
    {
        Chain chain, other;
        Streamline sl{&other, false, 7};
        int used = 0;
        ask(chain, sl, used);
        CHECK(sl.calls == 1 && other.count == 1 && chain.count == 1 && !used);
    }
    {
        Chain chain;
        Streamline sl{nullptr};
        int used = 0;
        nr::Seen s = ask(chain, sl, used);
        CHECK(chain.count == 1 && !s.released && !used);
    }
    return failures ? 1 : 0;
}
