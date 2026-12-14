#pragma once
#include <wchar.h>
#include <windows.h>

/* The forwarding half of a version.dll proxy: the exports of the system version.dll, one stub per export that jumps
   through swofty_fwd, and the attach steps that fill swofty_fwd from the real DLL. F1 25's loader (src/loader/version.c)
   and F1 Manager 2024's (f1m/loader/version.c) both include it once, at file scope, and export each stub as
   <name>=fwd_<name> in their .def. An export the real DLL lacks forwards to fwd_missing, which fails the call with
   ERROR_PROC_NOT_FOUND. */

static const char *const fwd_names[] = {
    "GetFileVersionInfoA",
    "GetFileVersionInfoByHandle",
    "GetFileVersionInfoExA",
    "GetFileVersionInfoExW",
    "GetFileVersionInfoSizeA",
    "GetFileVersionInfoSizeExA",
    "GetFileVersionInfoSizeExW",
    "GetFileVersionInfoSizeW",
    "GetFileVersionInfoW",
    "VerFindFileA",
    "VerFindFileW",
    "VerInstallFileA",
    "VerInstallFileW",
    "VerLanguageNameA",
    "VerLanguageNameW",
    "VerQueryValueA",
    "VerQueryValueW",
};
#define NFWD (sizeof fwd_names / sizeof *fwd_names)
__attribute__((used)) void *swofty_fwd[NFWD];

#define FWD(i, n)                                                                                                                \
    __asm__(".text\n.globl fwd_" #n "\n.def fwd_" #n "; .scl 2; .type 32; .endef\n"                                              \
            "fwd_" #n ": jmp *swofty_fwd+" #i "*8(%rip)\n");
FWD(0, GetFileVersionInfoA)
FWD(1, GetFileVersionInfoByHandle)
FWD(2, GetFileVersionInfoExA)
FWD(3, GetFileVersionInfoExW)
FWD(4, GetFileVersionInfoSizeA)
FWD(5, GetFileVersionInfoSizeExA)
FWD(6, GetFileVersionInfoSizeExW)
FWD(7, GetFileVersionInfoSizeW)
FWD(8, GetFileVersionInfoW)
FWD(9, VerFindFileA)
FWD(10, VerFindFileW)
FWD(11, VerInstallFileA)
FWD(12, VerInstallFileW)
FWD(13, VerLanguageNameA)
FWD(14, VerLanguageNameW)
FWD(15, VerQueryValueA)
FWD(16, VerQueryValueW)

static ULONG_PTR WINAPI fwd_missing(void)
{
    SetLastError(ERROR_PROC_NOT_FOUND);
    return 0;
}

/* The attach steps, as statements in DllMain (a macro, so the loader that expands it compiles to exactly what it did when
   it spelled them out): loads the system version.dll into `real`, NULL when that load fails or gives back the proxy
   `self`, leaving its path in `sys` (MAX_PATH * 2 characters); then points every stub at its export in `real`, or at
   fwd_missing when `real` lacks it or is NULL, counting those in `missing`. */
#define SWOFTY_FWD_ATTACH(self, sys, real, missing)                                                                              \
    UINT len = GetSystemDirectoryW(sys, MAX_PATH);                                                                               \
    wcscpy(sys + len, L"\\version.dll");                                                                                         \
    HMODULE real = LoadLibraryW(sys);                                                                                            \
    if (real == self)                                                                                                            \
        real = NULL;                                                                                                             \
    int missing = 0;                                                                                                             \
    for (size_t i = 0; i < NFWD; i++) {                                                                                          \
        swofty_fwd[i] = real ? (void *)GetProcAddress(real, fwd_names[i]) : NULL;                                                \
        if (!swofty_fwd[i]) {                                                                                                    \
            swofty_fwd[i] = (void *)fwd_missing;                                                                                 \
            missing++;                                                                                                           \
        }                                                                                                                        \
    }
