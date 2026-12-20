#include <windows.h>

/* Stands in for F1Manager24.exe: imports KeplerAPI_Initialise from KeplerAPI.dll, as the game does, and, with
   argument "version", loads version.dll after it; built with STATIC_VERSION it imports version.dll too, which
   Windows loads before KeplerAPI.dll, so each proxy gets to be first. It lives long enough for the loader's thread to
   write its log, and exits 0 when the call went through to the real DLL. */
int KeplerAPI_Initialise(void);
#ifdef STATIC_VERSION
DWORD WINAPI GetFileVersionInfoSizeW(LPCWSTR, LPDWORD);
#endif

int main(int argc, char **argv)
{
#ifdef STATIC_VERSION
    DWORD handle;
    GetFileVersionInfoSizeW(L"kernel32.dll", &handle);
#endif
    int answer = KeplerAPI_Initialise();
    if (argc > 1 && argv[1][0] == 'v' && !LoadLibraryW(L"version.dll"))
        return 2;
    Sleep(1500);
    return answer == 42 ? 0 : 1;
}
