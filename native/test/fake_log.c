#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>

static volatile LONG conversions;

static DWORD WINAPI convert(LPVOID p)
{
    FILETIME utc, local;
    (void)p;
    for (;;) {
        GetSystemTimeAsFileTime(&utc);
        FileTimeToLocalFileTime(&utc, &local);
        InterlockedIncrement(&conversions);
    }
}

/* Kills threads inside the local-time conversion until one of them leaves Wine's time zone lock taken: the next
   thread then converts nothing. The game's exit does the same to the loader's log writer, once in thousands of runs. */
static int take_zone_lock(void)
{
    for (int kills = 0; kills < 20000; kills++) {
        LONG before = conversions;
        HANDLE t = CreateThread(NULL, 0, convert, NULL, 0, NULL);
        if (!t)
            return 0;
        DWORD start = GetTickCount();
        while (conversions - before < 20 + kills % 50)
            if (GetTickCount() - start > 3000) {
                printf("the time zone lock is taken after %d kills\n", kills);
                return 1;
            }
        TerminateThread(t, 0);
        WaitForSingleObject(t, INFINITE);
        CloseHandle(t);
    }
    return 0;
}

/* Imports version.dll, so the loader attaches, and exits: the loader's log is all the test reads. With "exit" the
   time zone lock is gone first, and the game's window class makes the loader log more lines. */
int main(int argc, char **argv)
{
    GetFileVersionInfoSizeW(L"F1_25.exe", NULL);
    if (argc < 2 || strcmp(argv[1], "exit"))
        return 0;
    Sleep(200);
    if (!take_zone_lock())
        return 3;
    WNDCLASSEXW wc = {.cbSize = sizeof wc,
                      .lpfnWndProc = DefWindowProcW,
                      .hInstance = GetModuleHandleW(NULL),
                      .lpszClassName = L"EGO_WindowClass"};
    RegisterClassExW(&wc);
    return 0;
}
