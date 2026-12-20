#pragma once
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include "sha256.h"
#include "arm_gate.h"
#include "boot.h"
#include "loader_rows.h"

/* Swofty Std native's loader for F1 Manager 2024, the part every proxy shares. A proxy is a DLL the game's exe imports,
   placed beside the exe, whose DllMain calls swofty_f1m_loader_attach: version.c (the system version.dll, forwarded
   through the stubs it shares with F1 25's loader, src/loader/version_forward.h) and keplerapi.c (the game's own
   KeplerAPI.dll, forwarded by the export table). In any process but F1Manager24.exe, or when swofty\native\arm.json
   beside the exe is missing, it does nothing. When that file names this exe's SHA-256 and at least one capability, a
   thread of its own loads swofty_std.dll from the same folder, starts it, then has it load every DLL in
   swofty\native\plugins\ in name order. When the file lists track.slots, DllMain itself hashes the exe first and
   extends ERaceTrack (track_slots_early), since UE builds that enum during startup, before the thread would get to it.
   Both proxies may be in the folder: the first one Windows loads takes a mutex named for the process, and the other
   forwards its exports and does nothing else, so the core starts once. A proxy defines SWOFTY_F1M_PROXY, its file
   name, before it includes this. */

#define HOST_EXE L"F1Manager24.exe"
#define MAX_PLUGINS 64
#define HASH_CHUNK (4u << 20)

static wchar_t exe_path[MAX_PATH], native_dir[MAX_PATH];
static char forwards_line[MAX_PATH * 2 + 64];
static HANDLE log_file = INVALID_HANDLE_VALUE;
static char lines[16384];
static size_t lines_len;

static char exe_sha[65];
static double exe_seconds;
static int exe_hashed;
static char early_text[SWOFTY_F1M_ARM_MAX_BYTES];
static SwoftyF1mArm early_arm;
static int track_listed;
static char track_status[600];
static SwoftyF1mTrackSlot track_added[SWOFTY_F1M_TRACK_SLOTS_MAX];
static int track_added_count;
static SwoftyF1mEnumerator track_table[SWOFTY_F1M_TRACK_TABLE_CAP];
static char track_names[SWOFTY_F1M_TRACK_NAMES_BYTES];

static void note(const char *fmt, ...)
{
    char body[1024];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(body, sizeof body, fmt, ap);
    va_end(ap);
    if (n < 0)
        return;
    size_t len = (size_t)n < sizeof body ? (size_t)n : sizeof body - 1;
    if (lines_len + len + 2 < sizeof lines) {
        memcpy(lines + lines_len, body, len);
        lines_len += len;
        lines[lines_len++] = '\n';
        lines[lines_len] = 0;
    }
    if (log_file != INVALID_HANDLE_VALUE) {
        SYSTEMTIME t;
        GetLocalTime(&t);
        char line[1100];
        int m = snprintf(line, sizeof line, "%02u:%02u:%02u.%03u %.*s\r\n", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds,
                         (int)len, body);
        DWORD wrote;
        if (m > 0)
            WriteFile(log_file, line, (DWORD)((size_t)m < sizeof line ? (size_t)m : sizeof line - 1), &wrote, NULL);
    }
}

/* %LOCALAPPDATA%\F1Manager24\Saved\Swofty\loader.log, beside the game's own logs; the core writes its log there too
   unless the launcher's session grant names the session folder. */
static void open_log(void)
{
    wchar_t path[MAX_PATH];
    DWORD n = GetEnvironmentVariableW(L"LOCALAPPDATA", path, MAX_PATH);
    if (!n || n + 48 >= MAX_PATH)
        return;
    wcscpy(path + n, L"\\F1Manager24");
    CreateDirectoryW(path, NULL);
    wcscat(path, L"\\Saved");
    CreateDirectoryW(path, NULL);
    wcscat(path, L"\\Swofty");
    CreateDirectoryW(path, NULL);
    wcscat(path, L"\\loader.log");
    log_file = CreateFileW(path, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, CREATE_ALWAYS,
                           FILE_ATTRIBUTE_NORMAL, NULL);
}

/* The file at path, up to cap - 1 bytes, NUL-terminated in buf. 0 when it can't be read or is longer. */
static int read_small(const wchar_t *path, char *buf, DWORD cap)
{
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING,
                           FILE_ATTRIBUTE_NORMAL, NULL);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    DWORD got = 0;
    BOOL ok = ReadFile(h, buf, cap - 1, &got, NULL);
    char extra;
    DWORD more = 0;
    if (ok && got == cap - 1)
        ReadFile(h, &extra, 1, &more, NULL);
    CloseHandle(h);
    if (!ok || more)
        return 0;
    buf[got] = 0;
    return 1;
}

static int hash_file(const wchar_t *path, char hex[65], double *seconds)
{
    LARGE_INTEGER freq, t0, t1;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&t0);
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING,
                           FILE_FLAG_SEQUENTIAL_SCAN, NULL);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    unsigned char *buf = (unsigned char *)VirtualAlloc(NULL, HASH_CHUNK, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!buf) {
        CloseHandle(h);
        return 0;
    }
    SwoftySha256 s;
    swofty_sha256_init(&s);
    int ok = 1;
    for (;;) {
        DWORD got = 0;
        if (!ReadFile(h, buf, HASH_CHUNK, &got, NULL)) {
            ok = 0;
            break;
        }
        if (!got)
            break;
        swofty_sha256_update(&s, buf, got);
    }
    VirtualFree(buf, 0, MEM_RELEASE);
    CloseHandle(h);
    if (!ok)
        return 0;
    swofty_sha256_hex(&s, hex);
    QueryPerformanceCounter(&t1);
    *seconds = (double)(t1.QuadPart - t0.QuadPart) / (double)freq.QuadPart;
    return 1;
}

/* track.slots, in DllMain under the loader lock and before any of the exe's own code runs: UE builds ERaceTrack from
   its FEnumParams during startup, so the extended table has to be there first. Only kernel32 file reads, the hash's
   VirtualAlloc and one VirtualProtect; every check (the gate, the slots, this build's row, the stock enum) comes before
   the one write, which points the struct at a table in this DLL's own memory and never touches the exe file. A failed
   check leaves the enum stock and says why in track_status; it never unarms the rest. */
static void track_slots_early(const wchar_t *arm_path)
{
    if (!read_small(arm_path, early_text, sizeof early_text))
        return;
    if (swofty_f1m_arm_read(early_text, &early_arm) != SWOFTY_F1M_ARM_OK ||
        !swofty_f1m_arm_lists(&early_arm, SWOFTY_F1M_CAP_TRACK_SLOTS_NAME))
        return;
    track_listed = 1;
    if (!hash_file(exe_path, exe_sha, &exe_seconds)) {
        snprintf(track_status, sizeof track_status, "unavailable: the exe could not be read to hash it, error %lu",
                 GetLastError());
        return;
    }
    exe_hashed = 1;
    if (swofty_f1m_arm_for_exe(&early_arm, exe_sha) != SWOFTY_F1M_ARM_OK) {
        snprintf(track_status, sizeof track_status, "unavailable: arm.json names another exe's SHA-256");
        return;
    }
    if (early_arm.slots_error) {
        snprintf(track_status, sizeof track_status, "unavailable: track_slots: %s", early_arm.slots_error);
        note("track.slots: %s; ERaceTrack stays stock", track_status);
        return;
    }
    uintptr_t base = (uintptr_t)GetModuleHandleW(NULL);
    const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)base;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(base + (uintptr_t)dos->e_lfanew);
    if (dos->e_magic != IMAGE_DOS_SIGNATURE || nt->Signature != IMAGE_NT_SIGNATURE) {
        snprintf(track_status, sizeof track_status, "unavailable: the exe's image has no PE headers");
        return;
    }
    char why[400];
    SwoftyF1mTrackPlan plan;
    if (!swofty_f1m_track_plan(base, nt->OptionalHeader.SizeOfImage, SWOFTY_F1M_LOADER_ROWS,
                               sizeof SWOFTY_F1M_LOADER_ROWS / sizeof *SWOFTY_F1M_LOADER_ROWS, exe_sha, early_arm.slots,
                               early_arm.slot_count, track_table, SWOFTY_F1M_TRACK_TABLE_CAP, track_names, sizeof track_names,
                               &plan, why, sizeof why)) {
        snprintf(track_status, sizeof track_status, "unavailable: %s", why);
        note("track.slots: %s; ERaceTrack stays stock", track_status);
        return;
    }
    uintptr_t at = (uintptr_t)plan.params;
    if (!plan.entries) {
        snprintf(track_status, sizeof track_status, "ok");
        note("track.slots: ERaceTrack's FEnumParams at exe+%#llx checks out (stock, 30 enumerators); arm.json names no "
             "track, so it stays stock",
             (unsigned long long)(at - base));
        return;
    }
    void *field = (void *)&plan.params->enumerators;
    DWORD old = 0, back = 0;
    if (!VirtualProtect(field, 12, PAGE_READWRITE, &old)) {
        snprintf(track_status, sizeof track_status, "unavailable: VirtualProtect on ERaceTrack's FEnumParams failed, error %lu",
                 GetLastError());
        note("track.slots: %s; ERaceTrack stays stock", track_status);
        return;
    }
    plan.params->enumerators = track_table;
    MemoryBarrier();
    plan.params->count = plan.entries;
    VirtualProtect(field, 12, old, &back);
    if (plan.params->enumerators != track_table || plan.params->count != plan.entries) {
        snprintf(track_status, sizeof track_status, "unavailable: the write to ERaceTrack's FEnumParams did not hold");
        note("track.slots: %s", track_status);
        return;
    }
    for (int i = 0; i < early_arm.slot_count; i++)
        track_added[i] = early_arm.slots[i];
    track_added_count = early_arm.slot_count;
    snprintf(track_status, sizeof track_status, "ok");
    char list[400];
    swofty_f1m_track_list(track_added, track_added_count, list, sizeof list);
    note("track.slots: ERaceTrack's FEnumParams at exe+%#llx now has %d enumerators (page protection %#lx): %s; "
         "ERaceTrack_MAX stays 28",
         (unsigned long long)(at - base), plan.entries, old, list);
}

static int by_name(const void *a, const void *b) { return _wcsicmp((const wchar_t *)a, (const wchar_t *)b); }

static void load_plugins(HMODULE core)
{
    SwoftyF1mCoreLoadPluginFn load = (SwoftyF1mCoreLoadPluginFn)(void *)GetProcAddress(core, "SwoftyF1mCoreLoadPlugin");
    static wchar_t names[MAX_PLUGINS][MAX_PATH];
    int count = 0;
    wchar_t pattern[MAX_PATH];
    swprintf(pattern, MAX_PATH, L"%ls\\plugins\\*.dll", native_dir);
    WIN32_FIND_DATAW fd;
    HANDLE find = FindFirstFileW(pattern, &fd);
    if (find != INVALID_HANDLE_VALUE) {
        do {
            if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)
                continue;
            if (count == MAX_PLUGINS) {
                note("plugins: more than %d, the rest stay unloaded", MAX_PLUGINS);
                break;
            }
            wcsncpy(names[count], fd.cFileName, MAX_PATH - 1);
            names[count++][MAX_PATH - 1] = 0;
        } while (FindNextFileW(find, &fd));
        FindClose(find);
    }
    if (!count)
        return;
    if (!load) {
        note("plugins: swofty_std.dll has no SwoftyF1mCoreLoadPlugin; %d plugin(s) stay unloaded", count);
        return;
    }
    qsort(names, (size_t)count, sizeof names[0], by_name);
    for (int i = 0; i < count; i++) {
        wchar_t path[MAX_PATH];
        swprintf(path, MAX_PATH, L"%ls\\plugins\\%ls", native_dir, names[i]);
        load(path);
    }
}

static DWORD WINAPI arm_worker(LPVOID param)
{
    (void)param;
    open_log();
    if (log_file != INVALID_HANDLE_VALUE && lines_len) {
        DWORD wrote;
        WriteFile(log_file, lines, (DWORD)lines_len, &wrote, NULL);
    }
    note("swofty std native loader (%s proxy), pid %lu", SWOFTY_F1M_PROXY, GetCurrentProcessId());
    note("host: %ls", exe_path);
    note("forwards: %s", forwards_line);

    wchar_t arm_path[MAX_PATH];
    swprintf(arm_path, MAX_PATH, L"%ls\\arm.json", native_dir);
    static char arm_text[SWOFTY_F1M_ARM_MAX_BYTES];
    if (!read_small(arm_path, arm_text, sizeof arm_text)) {
        note("not armed: %ls could not be read, or is larger than %d bytes", arm_path, SWOFTY_F1M_ARM_MAX_BYTES - 1);
        return 0;
    }
    SwoftyF1mArm arm;
    int code = swofty_f1m_arm_read(arm_text, &arm);
    if (code != SWOFTY_F1M_ARM_OK) {
        note("not armed: arm.json: %s", swofty_f1m_arm_why(code));
        return 0;
    }
    char sha[65];
    double seconds = 0;
    if (exe_hashed) {
        memcpy(sha, exe_sha, sizeof sha);
        seconds = exe_seconds;
    } else if (!hash_file(exe_path, sha, &seconds)) {
        note("not armed: the exe could not be read to hash it, error %lu", GetLastError());
        return 0;
    }
    note("exe sha256 %s (hashed in %.2f s%s)", sha, seconds, exe_hashed ? ", in DllMain for track.slots" : "");
    code = swofty_f1m_arm_for_exe(&arm, sha);
    if (code != SWOFTY_F1M_ARM_OK) {
        note("not armed: arm.json: %s (it names %s)", swofty_f1m_arm_why(code), arm.exe_sha256);
        return 0;
    }
    char caps[512] = "";
    for (int i = 0; i < arm.count; i++) {
        if (strlen(caps) + strlen(arm.capabilities[i]) + 3 >= sizeof caps)
            break;
        if (i)
            strcat(caps, ", ");
        strcat(caps, arm.capabilities[i]);
    }
    note("armed for %s", caps);

    wchar_t core_path[MAX_PATH];
    swprintf(core_path, MAX_PATH, L"%ls\\swofty_std.dll", native_dir);
    HMODULE core = LoadLibraryW(core_path);
    if (!core) {
        note("core: %ls failed to load, error %lu", core_path, GetLastError());
        return 0;
    }
    SwoftyF1mCoreStartFn start = (SwoftyF1mCoreStartFn)(void *)GetProcAddress(core, "SwoftyF1mCoreStart");
    if (!start) {
        note("core: %ls has no SwoftyF1mCoreStart", core_path);
        return 0;
    }
    note("core: loaded %ls", core_path);
    SwoftyF1mBoot boot = {
        sizeof boot, SWOFTY_F1M_BOOT_VERSION, exe_path, native_dir, sha, lines, seconds, track_listed ? track_status : NULL,
        track_added, track_added_count};
    int started = start(&boot);
    if (started != 0) {
        note("core: SwoftyF1mCoreStart returned %d; plugins stay unloaded", started);
        return 0;
    }
    load_plugins(core);
    return 0;
}

/* The part of a proxy's DllMain after its exports are wired: fills forwards_line with `forwards` (what the proxy
   forwards to, for the log), then starts the loader when this is the game's exe, arm.json is there and no other proxy
   in the process has. */
static void swofty_f1m_loader_attach(const char *forwards)
{
    snprintf(forwards_line, sizeof forwards_line, "%s", forwards);
    GetModuleFileNameW(NULL, exe_path, MAX_PATH);
    wchar_t *slash = wcsrchr(exe_path, L'\\');
    if (!slash || _wcsicmp(slash + 1, HOST_EXE) != 0)
        return;
    size_t dir = (size_t)(slash - exe_path);
    if (dir + 32 >= MAX_PATH)
        return;
    wmemcpy(native_dir, exe_path, dir);
    wcscpy(native_dir + dir, L"\\swofty\\native");
    wchar_t arm_path[MAX_PATH];
    swprintf(arm_path, MAX_PATH, L"%ls\\arm.json", native_dir);
    if (GetFileAttributesW(arm_path) == INVALID_FILE_ATTRIBUTES)
        return;
    wchar_t once[64];
    swprintf(once, 64, L"Local\\SwoftyF1mLoader-%lu", GetCurrentProcessId());
    HANDLE mutex = CreateMutexW(NULL, FALSE, once);
    if (mutex && GetLastError() == ERROR_ALREADY_EXISTS) {
        CloseHandle(mutex);
        return;
    }
    track_slots_early(arm_path);
    HANDLE t = CreateThread(NULL, 0, arm_worker, NULL, 0, NULL);
    if (t)
        CloseHandle(t);
}
