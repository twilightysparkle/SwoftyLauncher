/* This process's memory for the loader's log line. Wine leaves a process's private bytes at 0, so under Proton the
   working set is given in their place and named as such; a number that cannot be read is never written as 0. */
#pragma once
#include <stddef.h>
#include <stdio.h>

typedef struct {
    long mib; /* 0 where neither number can be read */
    int working_set;
} LoaderMemory;

static inline LoaderMemory loader_memory(int read, size_t private_bytes, size_t working_set)
{
    LoaderMemory m = {0, 0};
    if (!read)
        return m;
    m.working_set = !private_bytes;
    m.mib = (long)((private_bytes ? private_bytes : working_set) >> 20);
    return m;
}

static inline void loader_memory_line(char *out, size_t cap, LoaderMemory start, LoaderMemory core, LoaderMemory addons,
                                      LoaderMemory end)
{
    if (!start.mib || !core.mib || !addons.mib || !end.mib) {
        snprintf(out, cap, "memory: unreadable, so what loading the addons took is not known");
        return;
    }
    snprintf(out, cap,
             "memory: %s %ld MiB before the addons; core %+ld, addons %+ld, mixin commit %+ld (the game's own threads "
             "run meanwhile)",
             start.working_set ? "working set" : "private", start.mib, core.mib - start.mib, addons.mib - core.mib,
             end.mib - addons.mib);
}
