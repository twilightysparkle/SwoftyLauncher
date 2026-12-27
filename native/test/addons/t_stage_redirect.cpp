#include "wine_test.hpp"

SWOFTY_REDIRECT(call_Fake_Callee, int) { return orig() + 100; }

SWOFTY_ADDON()
