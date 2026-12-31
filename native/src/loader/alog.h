#pragma once
#include <windows.h>
#include <stdio.h>
#include <string.h>

/* Asynchronous loader.log writer. Callers format the body on their own thread and push it with
   its UTC time and thread id into a bounded lock-free ring (Vyukov MPMC slots, one consumer); a
   background thread adds the local-time prefix and writes the lines in batches of up to 64 KB,
   waking every ALOG_PERIOD_MS or when the ring is half full. A write can hang with the drive, so
   while the writer runs no other thread writes: a producer that finds the ring full waits up to
   ALOG_FULL_WAIT_MS for it, then drops its line and counts it, and while the writer stays where it was the
   next ones drop theirs at once. The writer logs the count. A producer drains the ring itself, under the
   drain lock, before the writer runs (the loader is still in DllMain), once it is gone (the process is
   ending) and when it is the writer (its job). ALOG_RESERVE slots take crash lines only. Each thread's lines
   keep their order.
   alog_flush() has the writer write everything queued and waits up to ALOG_FLUSH_WAIT_MS for it (crash lines
   call it), and alog_flush_at_exit() drains without waiting on a writer thread the process already killed.
   Lines take the local time from an offset the writer keeps: under Wine the system's own conversion holds a lock,
   which a thread killed inside it never gives back, so a line formatted at exit must not call it.
   alog_run() has the writer run a job on its own stack before a drain (the crash lines of a thread
   with too little stack left to format them). */

#define ALOG_SLOTS 1024u
#define ALOG_TEXT 2048u
#define ALOG_LINE 2048u
#define ALOG_BATCH (64u * 1024u)
#define ALOG_PERIOD_MS 50u
#define ALOG_FLUSH_WAIT_MS 250u
#define ALOG_FULL_WAIT_MS 250u
#define ALOG_RESERVE 64u
#define ALOG_SPINS 4000
#define ALOG_ZONE_PERIOD_MS 60000u

typedef struct {
    unsigned long long seq;
    FILETIME utc;
    DWORD tid;
    unsigned int len;
    char text[ALOG_TEXT];
} AlogSlot;

typedef struct {
    HANDLE file;
    HANDLE wake;
    HANDLE thread;
    DWORD thread_id;
    CRITICAL_SECTION drain_lock;
    AlogSlot *slots;
    unsigned long long head __attribute__((aligned(64)));
    unsigned long long tail __attribute__((aligned(64)));
    volatile LONG woken;
    volatile LONG stop;
    volatile LONG live;
    volatile LONG started;
    volatile LONG dropped;
    unsigned long long flushed;      /* every line before it is written */
    unsigned long long full_at;      /* tail + 1 when a producer last waited in vain, 0 before */
    unsigned long long unflushed_at; /* flushed + 1 when a flush last did */
    volatile LONG helped;
    volatile LONG bypassed;
    void (*volatile job)(void);
    HANDLE job_done;
    char batch[ALOG_BATCH];
    unsigned int batch_len;
} Alog;

static Alog alog_state;
static long long alog_zone; /* local time minus UTC, in 100 ns */

static void alog_zone_refresh(void)
{
    FILETIME utc, local;
    GetSystemTimeAsFileTime(&utc);
    if (FileTimeToLocalFileTime(&utc, &local))
        __atomic_store_n(&alog_zone,
                         (long long)(((unsigned long long)local.dwHighDateTime << 32 | local.dwLowDateTime) -
                                     ((unsigned long long)utc.dwHighDateTime << 32 | utc.dwLowDateTime)),
                         __ATOMIC_RELAXED);
}

static int alog_format_line(char *out, const char *body, unsigned int n, const FILETIME *utc, DWORD tid)
{
    unsigned long long ticks = ((unsigned long long)utc->dwHighDateTime << 32 | utc->dwLowDateTime) +
                               (unsigned long long)__atomic_load_n(&alog_zone, __ATOMIC_RELAXED);
    FILETIME local = {(DWORD)ticks, (DWORD)(ticks >> 32)};
    SYSTEMTIME t;
    if (!FileTimeToSystemTime(&local, &t))
        memset(&t, 0, sizeof t);
    int k = snprintf(out, ALOG_LINE, "%04u-%02u-%02u %02u:%02u:%02u.%03u [%5lu] ", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute,
                     t.wSecond, t.wMilliseconds, tid);
    if (k < 0)
        k = 0;
    if (n > ALOG_LINE - (unsigned int)k - 3)
        n = ALOG_LINE - (unsigned int)k - 3;
    memcpy(out + k, body, n);
    k += (int)n;
    out[k++] = '\r';
    out[k++] = '\n';
    return k;
}

static void alog_write_batch(Alog *a)
{
    DWORD w;
    if (a->batch_len)
        WriteFile(a->file, a->batch, a->batch_len, &w, NULL);
    a->batch_len = 0;
    __atomic_store_n(&a->flushed, a->tail, __ATOMIC_RELEASE);
}

static void alog_tell_dropped(Alog *a)
{
    LONG n = __atomic_exchange_n(&a->dropped, 0, __ATOMIC_ACQ_REL);
    if (!n)
        return;
    char body[96];
    FILETIME now;
    GetSystemTimeAsFileTime(&now);
    int len = snprintf(body, sizeof body, "log: %ld line(s) dropped: the drive took too long to write the log", n);
    if (a->batch_len + ALOG_LINE > ALOG_BATCH)
        alog_write_batch(a);
    a->batch_len += (unsigned int)alog_format_line(a->batch + a->batch_len, body, (unsigned int)len, &now, GetCurrentThreadId());
}

static unsigned int alog_drain_locked(Alog *a)
{
    unsigned int count = 0;
    for (;;) {
        unsigned long long pos = a->tail;
        AlogSlot *s = &a->slots[pos & (ALOG_SLOTS - 1)];
        unsigned long long seq = __atomic_load_n(&s->seq, __ATOMIC_ACQUIRE);
        if (seq != pos + 1)
            break;
        if (a->batch_len + ALOG_LINE > ALOG_BATCH)
            alog_write_batch(a);
        a->batch_len += (unsigned int)alog_format_line(a->batch + a->batch_len, s->text, s->len, &s->utc, s->tid);
        __atomic_store_n(&s->seq, pos + ALOG_SLOTS, __ATOMIC_RELEASE);
        __atomic_store_n(&a->tail, pos + 1, __ATOMIC_RELEASE);
        count++;
    }
    alog_tell_dropped(a);
    alog_write_batch(a);
    return count;
}

static DWORD WINAPI alog_writer(LPVOID p)
{
    Alog *a = (Alog *)p;
    DWORD zone_at = GetTickCount();
    __atomic_store_n(&a->started, 1, __ATOMIC_RELEASE);
    while (!__atomic_load_n(&a->stop, __ATOMIC_ACQUIRE)) {
        WaitForSingleObject(a->wake, ALOG_PERIOD_MS);
        __atomic_store_n(&a->woken, 0, __ATOMIC_RELEASE);
        if (GetTickCount() - zone_at >= ALOG_ZONE_PERIOD_MS) {
            alog_zone_refresh();
            zone_at = GetTickCount();
        }
        void (*job)(void) = __atomic_load_n(&a->job, __ATOMIC_ACQUIRE);
        if (job)
            job();
        EnterCriticalSection(&a->drain_lock);
        alog_drain_locked(a);
        LeaveCriticalSection(&a->drain_lock);
        if (job) {
            __atomic_store_n(&a->job, NULL, __ATOMIC_RELEASE);
            SetEvent(a->job_done);
        }
    }
    return 0;
}

static int alog_start(HANDLE file)
{
    Alog *a = &alog_state;
    if (a->live || file == INVALID_HANDLE_VALUE)
        return 0;
    alog_zone_refresh();
    a->slots = (AlogSlot *)VirtualAlloc(NULL, sizeof(AlogSlot) * ALOG_SLOTS, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    if (!a->slots)
        return 0;
    for (unsigned int i = 0; i < ALOG_SLOTS; i++)
        a->slots[i].seq = i;
    a->head = a->tail = 0;
    a->flushed = a->full_at = a->unflushed_at = 0;
    a->stop = a->woken = a->started = a->dropped = 0;
    a->file = file;
    InitializeCriticalSectionAndSpinCount(&a->drain_lock, 4000);
    a->wake = CreateEventW(NULL, FALSE, FALSE, NULL);
    a->job = NULL;
    a->job_done = CreateEventW(NULL, FALSE, FALSE, NULL);
    a->thread = a->wake ? CreateThread(NULL, 64 * 1024, alog_writer, a, 0, &a->thread_id) : NULL;
    if (!a->thread) {
        if (a->wake)
            CloseHandle(a->wake);
        if (a->job_done)
            CloseHandle(a->job_done);
        a->job_done = NULL;
        DeleteCriticalSection(&a->drain_lock);
        VirtualFree(a->slots, 0, MEM_RELEASE);
        a->slots = NULL;
        return 0;
    }
    __atomic_store_n(&a->live, 1, __ATOMIC_RELEASE);
    return 1;
}

/* Nothing but a crash line, or one saying the starting window hangs (a few per start, and the process may be ended from
   outside right after), is worth the reserved slots, a flush or a wait for the drive. */
static int alog_urgent(const char *body) { return !strncmp(body, "[crash]", 7) || !strncmp(body, "[start] the game window", 23); }

/* The writer has begun and is not gone, so it is the only one to write. */
static int alog_running(Alog *a)
{
    return __atomic_load_n(&a->started, __ATOMIC_ACQUIRE) && WaitForSingleObject(a->thread, 0) == WAIT_TIMEOUT;
}

static void alog_pause(Alog *a, int turn)
{
    if (turn == 0 || turn >= ALOG_SPINS)
        SetEvent(a->wake);
    if (turn < ALOG_SPINS)
        SwitchToThread();
    else
        Sleep(1);
}

static int alog_try_push(Alog *a, const char *body, unsigned int n, const FILETIME *utc, DWORD tid)
{
    const long long room = alog_urgent(body) ? ALOG_SLOTS : ALOG_SLOTS - ALOG_RESERVE;
    unsigned long long pos = __atomic_load_n(&a->head, __ATOMIC_RELAXED);
    for (;;) {
        if ((long long)(pos - __atomic_load_n(&a->tail, __ATOMIC_ACQUIRE)) >= room)
            return 0;
        AlogSlot *s = &a->slots[pos & (ALOG_SLOTS - 1)];
        unsigned long long seq = __atomic_load_n(&s->seq, __ATOMIC_ACQUIRE);
        long long dif = (long long)(seq - pos);
        if (dif == 0) {
            if (__atomic_compare_exchange_n(&a->head, &pos, pos + 1, 1, __ATOMIC_RELAXED, __ATOMIC_RELAXED)) {
                s->utc = *utc;
                s->tid = tid;
                s->len = n;
                memcpy(s->text, body, n);
                __atomic_store_n(&s->seq, pos + 1, __ATOMIC_RELEASE);
                unsigned long long backlog = pos + 1 - __atomic_load_n(&a->tail, __ATOMIC_ACQUIRE);
                if (backlog >= ALOG_SLOTS / 2 && !__atomic_exchange_n(&a->woken, 1, __ATOMIC_ACQ_REL))
                    SetEvent(a->wake);
                return 1;
            }
        } else if (dif < 0) {
            return 0;
        } else {
            pos = __atomic_load_n(&a->head, __ATOMIC_RELAXED);
        }
    }
}

static int alog_lock_bounded(Alog *a, DWORD wait_ms)
{
    DWORD start = GetTickCount();
    while (!TryEnterCriticalSection(&a->drain_lock)) {
        if (GetTickCount() - start >= wait_ms)
            return 0;
        Sleep(1);
    }
    return 1;
}

/* 1 when the line is queued, or dropped and counted; 0 when nobody will write it, so the caller does. */
static int alog_push(const char *body, unsigned int n, const FILETIME *utc, DWORD tid)
{
    Alog *a = &alog_state;
    if (!__atomic_load_n(&a->live, __ATOMIC_ACQUIRE))
        return 0;
    if (n > ALOG_TEXT)
        n = ALOG_TEXT;
    if (alog_try_push(a, body, n, utc, tid))
        return 1;
    DWORD start = GetTickCount();
    for (int turn = 0;; turn++) {
        int running = GetCurrentThreadId() != a->thread_id && alog_running(a);
        unsigned long long tail = __atomic_load_n(&a->tail, __ATOMIC_ACQUIRE);
        if (running) {
            if (__atomic_load_n(&a->full_at, __ATOMIC_RELAXED) == tail + 1) {
                __atomic_fetch_add(&a->dropped, 1, __ATOMIC_RELAXED);
                return 1;
            }
            alog_pause(a, turn);
        } else if (alog_lock_bounded(a, ALOG_FLUSH_WAIT_MS)) {
            __atomic_fetch_add(&a->helped, 1, __ATOMIC_RELAXED);
            alog_drain_locked(a);
            LeaveCriticalSection(&a->drain_lock);
        }
        if (alog_try_push(a, body, n, utc, tid))
            return 1;
        if (GetTickCount() - start < ALOG_FULL_WAIT_MS)
            continue;
        if (!running) {
            __atomic_fetch_add(&a->bypassed, 1, __ATOMIC_RELAXED);
            return 0;
        }
        __atomic_store_n(&a->full_at, tail + 1, __ATOMIC_RELAXED);
        __atomic_fetch_add(&a->dropped, 1, __ATOMIC_RELAXED);
        return 1;
    }
}

static void alog_flush(void)
{
    Alog *a = &alog_state;
    if (!__atomic_load_n(&a->live, __ATOMIC_ACQUIRE) || GetCurrentThreadId() == a->thread_id)
        return;
    unsigned long long target = __atomic_load_n(&a->head, __ATOMIC_ACQUIRE);
    int running = alog_running(a);
    DWORD start = GetTickCount();
    for (int turn = 0; running; turn++) {
        unsigned long long flushed = __atomic_load_n(&a->flushed, __ATOMIC_ACQUIRE);
        if (flushed >= target)
            return;
        if (__atomic_load_n(&a->unflushed_at, __ATOMIC_RELAXED) == flushed + 1)
            break;
        if (GetTickCount() - start >= ALOG_FLUSH_WAIT_MS) {
            __atomic_store_n(&a->unflushed_at, flushed + 1, __ATOMIC_RELAXED);
            break;
        }
        alog_pause(a, turn);
    }
    /* A writer inside a write holds the lock. With the lock free no write hangs, so the line goes out from here. */
    if (!alog_lock_bounded(a, running ? 0 : ALOG_FLUSH_WAIT_MS))
        return;
    alog_drain_locked(a);
    LeaveCriticalSection(&a->drain_lock);
}

/* Runs job on the writer thread and waits at most wait_ms for it and the drain after it. 0 without a live writer, on
   the writer itself, or while another job is pending. */
static int alog_run(void (*job)(void), DWORD wait_ms)
{
    Alog *a = &alog_state;
    void (*none)(void) = NULL;
    if (!__atomic_load_n(&a->live, __ATOMIC_ACQUIRE) || !a->job_done || GetCurrentThreadId() == a->thread_id ||
        !__atomic_compare_exchange_n(&a->job, &none, job, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
        return 0;
    SetEvent(a->wake);
    WaitForSingleObject(a->job_done, wait_ms);
    return 1;
}

static void alog_flush_at_exit(void)
{
    Alog *a = &alog_state;
    if (!__atomic_load_n(&a->live, __ATOMIC_ACQUIRE))
        return;
    __atomic_store_n(&a->stop, 1, __ATOMIC_RELEASE);
    if (TryEnterCriticalSection(&a->drain_lock)) {
        alog_drain_locked(a);
        LeaveCriticalSection(&a->drain_lock);
    } else {
        alog_drain_locked(a);
    }
}

static inline void alog_stop(void)
{
    Alog *a = &alog_state;
    if (!__atomic_load_n(&a->live, __ATOMIC_ACQUIRE))
        return;
    __atomic_store_n(&a->stop, 1, __ATOMIC_RELEASE);
    SetEvent(a->wake);
    WaitForSingleObject(a->thread, 2000);
    EnterCriticalSection(&a->drain_lock);
    alog_drain_locked(a);
    LeaveCriticalSection(&a->drain_lock);
    CloseHandle(a->thread);
    CloseHandle(a->wake);
    if (a->job_done)
        CloseHandle(a->job_done);
    a->job_done = NULL;
    DeleteCriticalSection(&a->drain_lock);
    VirtualFree(a->slots, 0, MEM_RELEASE);
    a->slots = NULL;
    __atomic_store_n(&a->live, 0, __ATOMIC_RELEASE);
}
