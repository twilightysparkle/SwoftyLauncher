#pragma once
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

/* track.slots (STD-native.md): ERaceTrack past its stock ids. arm.json's `track_slots` names new enumerators
   ({"name": "Autopolis", "id": 29}); before UE builds the enum from its UHT FEnumParams, the loader points that
   struct at a table of the 30 stock entries, then ERaceTrack::<Name> = id for each slot, then
   ERaceTrack::ERaceTrack_MAX = 28. That last entry keeps MAX where the exe and the cooked assets have it: UE adds MAX
   only when the enum lacks one (UEnum::SetEnums), at the highest value + 1, which would move the assets'
   ERaceTrack_MAX records (and the data-only TrackID 28) off 28. Plain C that also compiles as C++, with no Windows
   calls and no allocation, so the loader can run it under the loader lock and the unit test runs on the host. */

#define SWOFTY_F1M_TRACK_SLOTS_MAX 99
#define SWOFTY_F1M_TRACK_NAME_MAX 63
#define SWOFTY_F1M_TRACK_FIRST_ID 29
#define SWOFTY_F1M_TRACK_LAST_ID 127
#define SWOFTY_F1M_TRACK_STOCK 30
#define SWOFTY_F1M_TRACK_PREFIX "ERaceTrack::"
#define SWOFTY_F1M_TRACK_OBJECT_FLAGS 0x45u
#define SWOFTY_F1M_TRACK_MAX_VALUE 28
#define SWOFTY_F1M_TRACK_TABLE_CAP (SWOFTY_F1M_TRACK_STOCK + SWOFTY_F1M_TRACK_SLOTS_MAX + 1)
#define SWOFTY_F1M_TRACK_NAMES_BYTES (SWOFTY_F1M_TRACK_SLOTS_MAX * (sizeof SWOFTY_F1M_TRACK_PREFIX + SWOFTY_F1M_TRACK_NAME_MAX))

typedef struct {
    const char *name;
    long long id;
} SwoftyF1mTrackSlot;

/* UECodeGen_Private::FEnumeratorParam. */
typedef struct {
    const char *name;
    int64_t value;
} SwoftyF1mEnumerator;

/* The head of UECodeGen_Private::FEnumParams (UE 5.1, no metadata), as far as the loader reads and writes it. */
typedef struct {
    void *outer_func;
    void *display_name_func;
    const char *name;
    const char *cpp_type;
    const SwoftyF1mEnumerator *enumerators;
    int32_t count;
    uint32_t object_flags;
} SwoftyF1mEnumParams;

#ifdef __cplusplus
static_assert(offsetof(SwoftyF1mEnumParams, enumerators) == 0x20, "FEnumParams.EnumeratorParams");
static_assert(offsetof(SwoftyF1mEnumParams, count) == 0x28, "FEnumParams.NumEnumerators");
static_assert(offsetof(SwoftyF1mEnumParams, object_flags) == 0x2c, "FEnumParams.ObjectFlags");
static_assert(sizeof(SwoftyF1mEnumerator) == 16, "FEnumeratorParam");
#else
_Static_assert(offsetof(SwoftyF1mEnumParams, enumerators) == 0x20, "FEnumParams.EnumeratorParams");
_Static_assert(offsetof(SwoftyF1mEnumParams, count) == 0x28, "FEnumParams.NumEnumerators");
_Static_assert(offsetof(SwoftyF1mEnumParams, object_flags) == 0x2c, "FEnumParams.ObjectFlags");
_Static_assert(sizeof(SwoftyF1mEnumerator) == 16, "FEnumeratorParam");
#endif

/* The stock enumerators in table order (Steam 1.11.0), and ERaceTrack_MAX, which UE adds after the highest value. */
static const char *const SWOFTY_F1M_TRACK_STOCK_NAMES[SWOFTY_F1M_TRACK_STOCK] = {
    "INVALID",
    "AlbertPark",
    "Bahrain",
    "Shanghai",
    "Baku",
    "Barcelona",
    "Monaco",
    "Montreal",
    "PaulRicard",
    "RedBullRing",
    "Silverstone",
    "Jeddah",
    "Hungaroring",
    "SpaFrancorchamps",
    "Monza",
    "MarinaBay",
    "Sochi",
    "Suzuka",
    "HermanosRodriguez",
    "CircuitOfTheAmericas",
    "Interlagos",
    "YasMarina",
    "Miami",
    "Zandvoort",
    "Imola",
    "Vegas",
    "Qatar",
    "FIRST",
    "LAST",
    "COUNT",
};
static const int64_t SWOFTY_F1M_TRACK_STOCK_VALUES[SWOFTY_F1M_TRACK_STOCK] = {
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 1, 26, 27,
};
#define SWOFTY_F1M_TRACK_MAX_NAME "ERaceTrack_MAX"
static const char SWOFTY_F1M_TRACK_MAX_ENTRY[] = "ERaceTrack::ERaceTrack_MAX";

static inline int swofty_f1m_track_lower(int c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }

/* FName compares ignore ASCII case, so the enum's names do too. */
static inline int swofty_f1m_track_same_name(const char *a, const char *b)
{
    for (; *a && *b; a++, b++)
        if (swofty_f1m_track_lower((unsigned char)*a) != swofty_f1m_track_lower((unsigned char)*b))
            return 0;
    return *a == *b;
}

static inline int swofty_f1m_track_ident(const char *s)
{
    size_t n = strlen(s);
    if (!n || n > SWOFTY_F1M_TRACK_NAME_MAX)
        return 0;
    if (!((s[0] >= 'A' && s[0] <= 'Z') || (s[0] >= 'a' && s[0] <= 'z') || s[0] == '_'))
        return 0;
    for (size_t i = 1; i < n; i++) {
        char c = s[i];
        if (!((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_'))
            return 0;
    }
    return 1;
}

/* 1 when the slots are valid: names are ASCII identifiers of at most 63 characters, unique and not a stock name (nor
   ERaceTrack_MAX or MAX, the names UE takes for the enum's MAX), ids are 29..127 (a save's header keeps the track id
   as a signed int8), unique and in ascending order. Else 0 with the reason in why. */
static inline int swofty_f1m_track_slots_check(const SwoftyF1mTrackSlot *s, int n, char *why, size_t cap)
{
    if (n < 0 || n > SWOFTY_F1M_TRACK_SLOTS_MAX) {
        snprintf(why, cap, "more than %d entries", SWOFTY_F1M_TRACK_SLOTS_MAX);
        return 0;
    }
    for (int i = 0; i < n; i++) {
        const char *name = s[i].name ? s[i].name : "";
        if (!swofty_f1m_track_ident(name)) {
            snprintf(why, cap, "entry %d: name \"%.*s\" is not an identifier of 1 to %d ASCII letters, digits or _", i,
                     SWOFTY_F1M_TRACK_NAME_MAX + 1, name, SWOFTY_F1M_TRACK_NAME_MAX);
            return 0;
        }
        int stock = swofty_f1m_track_same_name(name, SWOFTY_F1M_TRACK_MAX_NAME) || swofty_f1m_track_same_name(name, "MAX");
        for (int k = 0; k < SWOFTY_F1M_TRACK_STOCK && !stock; k++)
            stock = swofty_f1m_track_same_name(name, SWOFTY_F1M_TRACK_STOCK_NAMES[k]);
        if (stock) {
            snprintf(why, cap, "entry %d: %s is a stock ERaceTrack name", i, name);
            return 0;
        }
        for (int k = 0; k < i; k++)
            if (swofty_f1m_track_same_name(name, s[k].name)) {
                snprintf(why, cap, "entry %d: the name %s is also entry %d's", i, name, k);
                return 0;
            }
        if (s[i].id < SWOFTY_F1M_TRACK_FIRST_ID || s[i].id > SWOFTY_F1M_TRACK_LAST_ID) {
            snprintf(why, cap, "entry %d (%s): id %lld is outside %d..%d", i, name, s[i].id, SWOFTY_F1M_TRACK_FIRST_ID,
                     SWOFTY_F1M_TRACK_LAST_ID);
            return 0;
        }
        if (i && s[i].id <= s[i - 1].id) {
            snprintf(why, cap, "entry %d (%s): id %lld does not come after entry %d's %lld", i, name, s[i].id, i - 1,
                     s[i - 1].id);
            return 0;
        }
    }
    return 1;
}

static inline int swofty_f1m_track_in(uintptr_t lo, uintptr_t hi, const void *p, size_t n)
{
    uintptr_t a = (uintptr_t)p;
    return a >= lo && a <= hi && n <= hi - a;
}

/* The NUL-terminated string at p when it lies in [lo, hi) and is shorter than max, else NULL. */
static inline const char *swofty_f1m_track_str(uintptr_t lo, uintptr_t hi, const char *p, size_t max)
{
    if (!swofty_f1m_track_in(lo, hi, p, 1))
        return NULL;
    for (size_t i = 0; i < max && (uintptr_t)(p + i) < hi; i++)
        if (!p[i])
            return p;
    return NULL;
}

/* 1 when params (the track.slots.enum_params row) is ERaceTrack's stock FEnumParams inside the image [lo, hi): Name
   and CppType "ERaceTrack", NumEnumerators 30, ObjectFlags 0x45, and an EnumeratorParams table in the image whose
   every entry is the stock name and value. Pointers are checked against the image before they are read. Else 0 with
   why. */
static inline int swofty_f1m_track_rows_check(const SwoftyF1mEnumParams *params, uintptr_t lo, uintptr_t hi, char *why,
                                              size_t cap)
{
    if (!swofty_f1m_track_in(lo, hi, params, sizeof *params)) {
        snprintf(why, cap, "track.slots.enum_params: outside the image");
        return 0;
    }
    const char *name = swofty_f1m_track_str(lo, hi, params->name, 64);
    const char *cpp = swofty_f1m_track_str(lo, hi, params->cpp_type, 64);
    if (!name || strcmp(name, "ERaceTrack") || !cpp || strcmp(cpp, "ERaceTrack")) {
        snprintf(why, cap, "track.slots.enum_params: Name/CppType is not ERaceTrack");
        return 0;
    }
    if (params->count != SWOFTY_F1M_TRACK_STOCK || params->object_flags != SWOFTY_F1M_TRACK_OBJECT_FLAGS) {
        snprintf(why, cap, "track.slots.enum_params: NumEnumerators %d, ObjectFlags %#x (stock: %d, %#x)", (int)params->count,
                 (unsigned)params->object_flags, SWOFTY_F1M_TRACK_STOCK, SWOFTY_F1M_TRACK_OBJECT_FLAGS);
        return 0;
    }
    const SwoftyF1mEnumerator *table = params->enumerators;
    if (!swofty_f1m_track_in(lo, hi, table, sizeof *table * SWOFTY_F1M_TRACK_STOCK)) {
        snprintf(why, cap, "track.slots.enum_params: EnumeratorParams is outside the image");
        return 0;
    }
    for (int i = 0; i < SWOFTY_F1M_TRACK_STOCK; i++) {
        const char *e = swofty_f1m_track_str(lo, hi, table[i].name, 96);
        size_t pre = sizeof SWOFTY_F1M_TRACK_PREFIX - 1;
        if (!e || strncmp(e, SWOFTY_F1M_TRACK_PREFIX, pre) || strcmp(e + pre, SWOFTY_F1M_TRACK_STOCK_NAMES[i]) ||
            table[i].value != SWOFTY_F1M_TRACK_STOCK_VALUES[i]) {
            snprintf(why, cap, "track.slots.enum_params: enumerator %d is not ERaceTrack::%s = %lld", i,
                     SWOFTY_F1M_TRACK_STOCK_NAMES[i], (long long)SWOFTY_F1M_TRACK_STOCK_VALUES[i]);
            return 0;
        }
    }
    return 1;
}

/* Fills out with the 30 stock entries (stock's own pointers), ERaceTrack::<name> = id for each slot (the names written
   into names) and, when there is a slot, ERaceTrack::ERaceTrack_MAX = 28. The number of entries, or -1 when out or
   names is too small. */
static inline int swofty_f1m_track_table(const SwoftyF1mEnumerator *stock, const SwoftyF1mTrackSlot *s, int n,
                                         SwoftyF1mEnumerator *out, int out_cap, char *names, size_t names_cap)
{
    if (n < 0 || SWOFTY_F1M_TRACK_STOCK + n + (n > 0) > out_cap)
        return -1;
    for (int i = 0; i < SWOFTY_F1M_TRACK_STOCK; i++)
        out[i] = stock[i];
    size_t used = 0;
    for (int i = 0; i < n; i++) {
        size_t need = sizeof SWOFTY_F1M_TRACK_PREFIX - 1 + strlen(s[i].name) + 1;
        if (used + need > names_cap)
            return -1;
        char *at = names + used;
        memcpy(at, SWOFTY_F1M_TRACK_PREFIX, sizeof SWOFTY_F1M_TRACK_PREFIX - 1);
        memcpy(at + sizeof SWOFTY_F1M_TRACK_PREFIX - 1, s[i].name, strlen(s[i].name) + 1);
        used += need;
        out[SWOFTY_F1M_TRACK_STOCK + i].name = at;
        out[SWOFTY_F1M_TRACK_STOCK + i].value = s[i].id;
    }
    if (!n)
        return SWOFTY_F1M_TRACK_STOCK;
    out[SWOFTY_F1M_TRACK_STOCK + n].name = SWOFTY_F1M_TRACK_MAX_ENTRY;
    out[SWOFTY_F1M_TRACK_STOCK + n].value = SWOFTY_F1M_TRACK_MAX_VALUE;
    return SWOFTY_F1M_TRACK_STOCK + n + 1;
}

/* A row the loader reads before the game starts, by build: the image offset of what the row resolves to on that build
   (loader_rows.h, which tools/sites.py writes from re/db). */
typedef struct {
    const char *sha256, *row;
    uint32_t rva;
} SwoftyF1mLoaderRow;

/* The row's offset on the build whose SHA-256 is sha256 (any case), 0 when the table has none. */
static inline uint32_t swofty_f1m_loader_rva(const SwoftyF1mLoaderRow *rows, size_t n, const char *sha256, const char *row)
{
    for (size_t i = 0; i < n; i++) {
        if (strcmp(rows[i].row, row) || strlen(rows[i].sha256) != strlen(sha256))
            continue;
        size_t k = 0;
        while (rows[i].sha256[k] &&
               swofty_f1m_track_lower((unsigned char)rows[i].sha256[k]) == swofty_f1m_track_lower((unsigned char)sha256[k]))
            k++;
        if (!rows[i].sha256[k])
            return rows[i].rva;
    }
    return 0;
}

/* What the loader writes: the FEnumParams to point at table, with entries entries (0: nothing to write). */
typedef struct {
    SwoftyF1mEnumParams *params;
    int entries;
} SwoftyF1mTrackPlan;

/* Everything track.slots checks before it writes, in the image [base, base + size) of the build whose SHA-256 is
   sha256: the slots, then this build's row, then the stock enum at it. With slots, it builds the table in table
   and names. 1 with the plan, else 0 with why. */
static inline int swofty_f1m_track_plan(uintptr_t base, size_t size, const SwoftyF1mLoaderRow *rows, size_t nrows,
                                        const char *sha256, const SwoftyF1mTrackSlot *slots, int n, SwoftyF1mEnumerator *table,
                                        int table_cap, char *names, size_t names_cap, SwoftyF1mTrackPlan *plan, char *why,
                                        size_t cap)
{
    plan->params = NULL;
    plan->entries = 0;
    char inner[200];
    if (!swofty_f1m_track_slots_check(slots, n, inner, sizeof inner)) {
        snprintf(why, cap, "track_slots: %s", inner);
        return 0;
    }
    uint32_t p = swofty_f1m_loader_rva(rows, nrows, sha256, "track.slots.enum_params");
    if (!p) {
        snprintf(why, cap,
                 "track.slots.enum_params: no row for this build (its build file lists it as not resolving, or has none)");
        return 0;
    }
    const SwoftyF1mEnumParams *params = (const SwoftyF1mEnumParams *)(base + p);
    if (!swofty_f1m_track_rows_check(params, base, base + size, why, cap))
        return 0;
    plan->params = (SwoftyF1mEnumParams *)(base + p);
    if (!n)
        return 1;
    int entries = swofty_f1m_track_table(params->enumerators, slots, n, table, table_cap, names, names_cap);
    if (entries < 0) {
        snprintf(why, cap, "track_slots: the table does not fit");
        return 0;
    }
    plan->entries = entries;
    return 1;
}

/* "Autopolis=29, Jerez=30" into buf (cut short with "..." when it does not fit). */
static inline void swofty_f1m_track_list(const SwoftyF1mTrackSlot *s, int n, char *buf, size_t cap)
{
    size_t used = 0;
    if (cap)
        buf[0] = 0;
    for (int i = 0; i < n && used + 1 < cap; i++) {
        int w = snprintf(buf + used, cap - used, "%s%s=%lld", i ? ", " : "", s[i].name, s[i].id);
        if (w < 0 || (size_t)w >= cap - used) {
            if (cap > 4)
                memcpy(buf + cap - 4, "...", 4);
            return;
        }
        used += (size_t)w;
    }
}
