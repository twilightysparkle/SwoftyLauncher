#define WIN32_LEAN_AND_MEAN
#include "version_forward.h"
#define SWOFTY_F1M_PROXY "version.dll"
#include "loader_core.h"

/* Swofty Std native's loader for F1 Manager 2024 as a proxy for the system version.dll, which the game's exe imports:
   every export is forwarded through the stubs it shares with F1 25's loader (src/loader/version_forward.h), the rest
   is loader_core.h. */

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, LPVOID reserved)
{
    (void)reserved;
    if (reason != DLL_PROCESS_ATTACH)
        return TRUE;
    DisableThreadLibraryCalls(self);

    wchar_t sys[MAX_PATH * 2];
    SWOFTY_FWD_ATTACH(self, sys, real, missing)
    wchar_t to[MAX_PATH] = L"";
    if (real)
        GetModuleFileNameW(real, to, MAX_PATH);
    char forwards[MAX_PATH * 2 + 64];
    snprintf(forwards, sizeof forwards, "%d of %d resolved, to %ls", (int)NFWD - missing, (int)NFWD,
             to[0] ? to : L"(no system version.dll loaded)");
    swofty_f1m_loader_attach(forwards);
    return TRUE;
}
