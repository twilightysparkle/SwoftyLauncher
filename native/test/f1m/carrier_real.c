#include <windows.h>

/* A stand-in for the game's KeplerAPI.dll, which the stand-in proxy forwards to as KeplerAPI_real.dll. */
__declspec(dllexport) int KeplerAPI_Initialise(void) { return 42; }

BOOL WINAPI DllMain(HINSTANCE h, DWORD reason, LPVOID reserved)
{
    (void)h;
    (void)reason;
    (void)reserved;
    return TRUE;
}
