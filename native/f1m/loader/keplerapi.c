#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#define SWOFTY_F1M_PROXY "KeplerAPI.dll"
#include "loader_core.h"

/* Swofty Std native's loader for F1 Manager 2024 as a stand-in for the game's own KeplerAPI.dll, for a copy where
   Windows loads its own version.dll and never the proxy beside the exe (Exploit Protection's "prefer System32", a
   KnownDLLs entry, a module of another program that loaded the system's first). The name is one the exe imports that
   Windows has no copy of, so none of those reaches it. The game's own DLL sits beside it as KeplerAPI_real.dll and
   every export is a forwarder to it (keplerapi.def, from native/f1m/tools/kepler_def.py), so Windows loads it when it
   binds the exe's imports and this DLL holds no stubs. The launcher places it only for the KeplerAPI.dll it has the
   export table of, since an export the game imports and the real DLL lacks would stop the game at its start. */

#define REAL L"KeplerAPI_real.dll"

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, LPVOID reserved)
{
    (void)reserved;
    if (reason != DLL_PROCESS_ATTACH)
        return TRUE;
    DisableThreadLibraryCalls(self);

    wchar_t real[MAX_PATH + 32];
    DWORD n = GetModuleFileNameW(self, real, MAX_PATH);
    wchar_t *slash = n && n < MAX_PATH ? wcsrchr(real, L'\\') : NULL;
    int found = 0;
    if (slash) {
        wcscpy(slash + 1, REAL);
        found = GetFileAttributesW(real) != INVALID_FILE_ATTRIBUTES;
    } else {
        wcscpy(real, REAL);
    }
    char forwards[MAX_PATH * 2 + 96];
    snprintf(forwards, sizeof forwards, "every export to %ls (%s)", real, found ? "found" : "missing");
    swofty_f1m_loader_attach(forwards);
    return TRUE;
}
