#pragma once
#include <string.h>

/* Keeps the name of a user's folder out of loader.log, which Send Logs sends and where the name is often the
   player's own: C:\Users\<user>\AppData\Local\Swofty, Z:\home\<user>\.local\share\swofty, the same <user> the
   launcher's own log writes. Proton's steamuser and Public name nobody and stay. Plain C without allocations:
   the lines it sees include crash lines. */

static inline int scrub_sep(char c) { return c == '\\' || c == '/'; }

static inline int scrub_letter(char c) { return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z'); }

static inline size_t scrub_starts(const char *at, const char *word) /* word is lower case */
{
    size_t n = 0;
    for (; word[n]; n++) {
        char c = at[n] >= 'A' && at[n] <= 'Z' ? (char)(at[n] - 'A' + 'a') : at[n];
        if (c != word[n])
            return 0;
    }
    return n;
}

static inline size_t scrub_seps(const char *at)
{
    size_t n = 0;
    while (scrub_sep(at[n]))
        n++;
    return n;
}

/* This computer's user, lower case: replaced as any part of a path, such as in a data folder moved to another
   drive, and whole where nothing after it says where it ends. */
static char scrub_known[2][128];

/* Takes the name a profile folder or user variable ends in. A name too common as a folder is left to the rules
   below. */
static inline void scrub_know(const char *folder)
{
    static const char *const common[] = {"steamuser", "public", "swofty",  "steam",     "game",   "games",   "user",
                                         "users",     "home",   "data",    "media",     "common", "windows", "local",
                                         "mods",      "logs",   "desktop", "documents", "appdata"};
    const char *name = folder;
    for (const char *p = folder; *p; p++)
        if (scrub_sep(*p) && p[1] && !scrub_sep(p[1]))
            name = p + 1;
    size_t n = strcspn(name, "\\/");
    char lower[sizeof scrub_known[0]];
    if (n < 3 || n >= sizeof lower)
        return;
    for (size_t i = 0; i < n; i++)
        lower[i] = name[i] >= 'A' && name[i] <= 'Z' ? (char)(name[i] - 'A' + 'a') : name[i];
    lower[n] = 0;
    for (size_t i = 0; i < sizeof common / sizeof common[0]; i++)
        if (!strcmp(lower, common[i]))
            return;
    for (size_t i = 0; i < 2; i++)
        if (!scrub_known[i][0] || !strcmp(scrub_known[i], lower)) {
            memcpy(scrub_known[i], lower, n + 1);
            return;
        }
}

static inline int scrub_joins(char c)
{
    return scrub_letter(c) || (c >= '0' && c <= '9') || c == '_' || c == '-' || c == '~' || (unsigned char)c >= 0x80;
}

/* The length of a known name standing whole at `at`; 0 when none does. */
static inline size_t scrub_known_at(const char *at)
{
    for (size_t i = 0; i < 2; i++) {
        size_t n = scrub_known[i][0] ? scrub_starts(at, scrub_known[i]) : 0;
        if (n && !scrub_joins(at[n]) && !(at[n] == '.' && scrub_joins(at[n + 1])))
            return n;
    }
    return 0;
}

/* The next user folder name in text from `from` on: its start, and its length in *len; NULL when there is none. */
static inline const char *scrub_next(const char *from, const char *text, size_t *len)
{
    for (const char *p = from; *p; p++) {
        if (!scrub_sep(*p) || (p > text && scrub_sep(p[-1])))
            continue;
        char before = p > text ? p[-1] : ' ';
        /* "C:", not the "http:" of an address */
        int drive = before == ':' && p - text >= 2 && (p - text == 2 || !scrub_letter(p[-3]));
        int rooted = drive || before == ' ' || before == '"' || before == '\'' || before == '(' || before == '=' ||
                     before == '[' || before == '\t' || (p - text >= 5 && scrub_starts(p - 5, "unix:"));
        const char *at = p + scrub_seps(p);
        if ((*len = scrub_known_at(at)))
            return at;
        size_t n = scrub_starts(at, "users");
        if (!n)
            n = scrub_starts(at, "documents and settings");
        if (n && *p != '\\' && !drive)
            n = 0;
        if (!n && rooted) {
            n = scrub_starts(at, "home");
            if (!n)
                n = scrub_starts(at, "media");
        }
        if (!n && scrub_starts(at, "run") && scrub_sep(at[3])) {
            at += 3 + scrub_seps(at + 3);
            n = scrub_starts(at, "media");
        }
        if (!n || !scrub_sep(at[n]))
            continue;
        const char *name = at + n + scrub_seps(at + n);
        size_t end = scrub_known_at(name);
        if (!end)
            while (name[end] && !scrub_sep(name[end]) && name[end] != '"' && name[end] != ':' && name[end] != '\n')
                end++;
        if (!end || scrub_starts(name, "<user>") || (end == 9 && scrub_starts(name, "steamuser")) ||
            (end == 6 && scrub_starts(name, "public")))
            continue;
        *len = end;
        return name;
    }
    return NULL;
}

/* text into out, cut to cap, with every user folder name as <user>. */
static inline void scrub_users(char *out, size_t cap, const char *text)
{
    size_t used = 0, len = 0;
    const char *from = text;
    while (cap && *from) {
        const char *name = scrub_next(from, text, &len);
        const char *stop = name ? name : from + strlen(from);
        for (; from < stop && used + 1 < cap; from++)
            out[used++] = *from;
        if (!name)
            break;
        for (const char *u = "<user>"; *u && used + 1 < cap; u++)
            out[used++] = *u;
        from = name + len;
    }
    if (cap)
        out[used] = 0;
}
