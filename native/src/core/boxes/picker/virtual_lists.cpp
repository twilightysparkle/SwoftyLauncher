#include "core/boxes/picker/picker.hpp"

#include "core/runtime/runtime.hpp"

#include "core/apply/content/appliers.hpp"

#include <iterator>
#include <optional>

namespace era_picker {

// Virtual entrant lists. The game loads the rows of entrants.entrant_lists up to the table's count as list objects,
// and a list's stat id is a byte (255) while an entrant setup mode holds 32 lists. A box can instead name a list
// whose rows lie above the count: the game never loads it, so it takes no id and no slot. On a press the core reads
// those rows with the game's own Sess_Parse_EntrantList (0x142453c40: int *ordinal, row key, list, driver
// registry; the row key is a GdbTableCursor {container char[256] at +0, row char[256] at +0x100, count at +0x200}
// that it joins as container.row; it pushes 0x88 EntrantRecords into list+8 = {allocator, begin, end, capacity}) and
// swaps the result into the host list VIRTUAL_HOST, which is in swofty_f1's entrant lists like any box list. The
// next press, or a press of a stock box, swaps the host's own entrants back. Parsed vectors stay cached per row
// path for the session's life: the game may still hold records of a list it copied, so nothing is freed.

constexpr size_t KEY_ROW = 0x100, KEY_COUNT = 0x200, KEY_SIZE = 0x210;

void parse_list_entry(int *ordinal, const void *row_key, void *list, void *registry)
{
    if (registry)
        virtual_lists.boot_registry = registry;
    virtual_lists.parse_list_orig(ordinal, row_key, list, registry);
}

// The row of entrants.entrant_lists labelled `label` that the game did not load: the build's virtual-list step puts
// those rows at VIRTUAL_BASE and up (packages/core/src/games/f1_25/game_db/virtual_lists.rs, BASE).
constexpr int64_t VIRTUAL_BASE = 10000;
std::string virtual_row(const char *label)
{
    const SwoftyDb *db = runtime::db_table();
    if (!label || !db || !db->available || !db->available())
        return {};
    for (int64_t i = VIRTUAL_BASE; i < VIRTUAL_BASE + 4096; ++i) {
        std::string row = "entrants.entrant_lists.entrant_list_" + std::to_string(i);
        const char *name = nullptr;
        if (db->string_at((row + "._metadata_").c_str(), &name) != SWOFTY_ASSET_OK || !name)
            break;
        if (!strncmp(name, label, 128))
            return row;
    }
    return {};
}

void unfill_virtual()
{
    if (!filled.host)
        return;
    memcpy(static_cast<uint8_t *>(filled.host) + LIST_VECTOR, filled.own.data(), LIST_VECTOR_SIZE);
    filled = {};
}

// Parses `rows` into one entrant vector, in order: the game's parser pushes each row's entrants onto the list it is
// given, so a composed list (content.package from_lists) is the parser run once per row on the same list. Each call
// must add entrants and keep the ones before; otherwise `why` says what happened and nothing is returned.
std::optional<std::array<uint8_t, LIST_VECTOR_SIZE>> parse_rows(const std::vector<std::string> &rows, std::string &why)
{
    uintptr_t slot = swofty::api->resolve("g_Ne_DefaultAllocator"), heap = 0;
    if (!slot || !mem::read(slot, heap) || !heap) {
        why = "the game's default allocator is not found";
        return std::nullopt;
    }
    alignas(16) uint8_t list[0x40] = {};
    alignas(16) uint8_t no_registry[0x20] = {}; // read as an empty {_, begin +8, end +0x10} vector
    memcpy(list + LIST_VECTOR, &heap, sizeof heap);
    int ordinal = 1;
    void *registry = virtual_lists.boot_registry.load();
    int64_t had = 0;
    for (auto &row : rows) {
        // row is "entrants.entrant_lists.entrant_list_<n>": container and row name of the key the parser joins
        alignas(16) uint8_t key[KEY_SIZE] = {};
        size_t dot = row.rfind('.');
        if (dot == std::string::npos || dot >= KEY_ROW || row.size() - dot - 1 >= KEY_ROW) {
            why = row + " is not a row path";
            return std::nullopt;
        }
        memcpy(key, row.data(), dot);
        memcpy(key + KEY_ROW, row.data() + dot + 1, row.size() - dot - 1);
        int32_t uncounted = -1;
        memcpy(key + KEY_COUNT, &uncounted, sizeof uncounted);
        key[KEY_COUNT + 4] = 1;
        virtual_lists.parse_list_orig(&ordinal, key, list, registry ? registry : no_registry);
        uintptr_t begin = 0, end = 0;
        memcpy(&begin, list + LIST_VECTOR + 8, 8);
        memcpy(&end, list + LIST_VECTOR + 16, 8);
        int64_t now = logic::entrant_count(begin, end);
        if (now <= had) {
            why = row + (now < had ? " cleared the entrants read before it" : " added no entrants");
            return std::nullopt;
        }
        had = now;
    }
    if (!had) {
        why = "no rows";
        return std::nullopt;
    }
    std::array<uint8_t, LIST_VECTOR_SIZE> v{};
    memcpy(v.data(), list + LIST_VECTOR, LIST_VECTOR_SIZE);
    return v;
}

// The entrants a composed grid takes its drivers from, seat by seat (content.package drivers_by_seat): the box's own,
// named by key in the parse cache.
struct OwnSeats {
    std::string key;
    uintptr_t begin = 0, end = 0;
};

OwnSeats seats_of(std::string key, const uint8_t *vector)
{
    OwnSeats s{std::move(key)};
    memcpy(&s.begin, vector + 8, sizeof s.begin);
    memcpy(&s.end, vector + 16, sizeof s.end);
    return s;
}

void seat_drivers(const std::array<uint8_t, LIST_VECTOR_SIZE> &v, const OwnSeats &own, const std::string &key)
{
    OwnSeats composed = seats_of({}, v.data());
    int64_t cars = logic::entrant_count(composed.begin, composed.end), mine = logic::entrant_count(own.begin, own.end);
    size_t seated = cars > 0 && mine > 0 ? logic::take_seats(reinterpret_cast<uint8_t *>(composed.begin), size_t(cars),
                                                             reinterpret_cast<const uint8_t *>(own.begin), size_t(mine))
                                         : 0;
    if (virtual_lists.virtual_lines.note())
        swofty::log("[era] %s: %zu of %lld seats take the box's own drivers%s", key.c_str(), seated, (long long)cars,
                    int64_t(seated) < cars ? "; the rest keep their lists' drivers" : "");
}

// The entrants of `rows` as the game's parser reads them, with the drivers of `seats` when given: parsed once per row
// set and kept for the session. key names them; nullptr when they can't be read (why says so).
const std::array<uint8_t, LIST_VECTOR_SIZE> *parsed_entrants(const std::vector<std::string> &rows, const OwnSeats *seats,
                                                             std::string &key, std::string &why)
{
    key.clear();
    for (auto &row : rows)
        key += (key.empty() ? "" : "+") + row;
    if (seats)
        key += " seats " + seats->key;
    auto it = virtual_lists.parsed_lists.find(key);
    if (it == virtual_lists.parsed_lists.end()) {
        auto v = parse_rows(rows, why);
        if (!v)
            return nullptr;
        if (seats)
            seat_drivers(*v, *seats, key);
        it = virtual_lists.parsed_lists.emplace(key, *v).first;
    }
    return &it->second;
}

// The own entrants of a virtual list's row, for its composed grid's drivers.
std::optional<OwnSeats> row_seats(const std::string &row, std::string &why)
{
    std::string key;
    auto v = parsed_entrants({row}, nullptr, key, why);
    if (!v)
        return std::nullopt;
    return seats_of(row, v->data());
}

// Parses `rows` (once per row set) and swaps their entrants into `host`, seated with the drivers of `seats` when
// given; false leaves the host as it was.
bool fill_virtual(void *host, const std::vector<std::string> &rows, std::string &why, const OwnSeats *seats = nullptr)
{
    if (!host || !virtual_lists.parse_list_orig || rows.empty()) {
        why = "nothing to read";
        return false;
    }
    std::string key;
    auto v = parsed_entrants(rows, seats, key, why);
    if (!v)
        return false;
    unfill_virtual();
    filled.host = host;
    filled.row = key;
    memcpy(filled.own.data(), static_cast<uint8_t *>(host) + LIST_VECTOR, LIST_VECTOR_SIZE);
    memcpy(static_cast<uint8_t *>(host) + LIST_VECTOR, v->data(), LIST_VECTOR_SIZE);
    return true;
}

// The rows a press of `label` reads: the rows of the lists its content.package names in from_lists, as the record is
// now, else `row`. A named list that is not a virtual list is left out (logged). `row` is a virtual list's own row,
// read when no named list is left; for a list the game loaded it is empty, and no rows leave its own entrants.
std::vector<std::string> press_rows(const char *label, const swofty_core::apply::content::Composed &composition,
                                    const std::string &row)
{
    std::vector<std::string> left_out;
    auto rows =
        logic::press_rows(composition.lists, [](const std::string &name) { return virtual_row(name.c_str()); }, row, left_out);
    for (auto &name : left_out)
        if (virtual_lists.virtual_lines.note())
            swofty::log("[era] %s pressed: from_lists names %s, which is not a virtual list; left out", label, name.c_str());
    return rows;
}

// The list a press of `label` selects in the game: VIRTUAL_HOST for a virtual list, else the label itself.
std::string pressed_list(const char *label)
{
    if (!label)
        return {};
    if (!virtual_lists.parse_list_bound || virtual_row(label).empty())
        return label;
    return VIRTUAL_HOST;
}

void restore_lists()
{
    unfill_virtual();
    logic::put_back_cuts(picker.narrowed, picker.narrowed_count, false, put_back_failed);
}

void restore()
{
    restore_lists();
    put_back_drs();
}

// SWOFTY_RECOMPOSE_AT_PRESS=<entrant list>:<piece list>, for the test box: a press of that composed box composes it
// again at once with the piece in place of its last list (logic::swap_in_piece with no group), the call a team select
// pick of a model outside the field makes, so the pick's grid can be driven without the pick's screen.
static void recompose_at_press(const char *list)
{
    char v[256] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_RECOMPOSE_AT_PRESS", v, sizeof v);
    if (!n || n >= sizeof v)
        return;
    std::string want(v, n);
    size_t colon = want.find(':');
    if (colon == std::string::npos || want.compare(0, colon, list) != 0)
        return;
    std::string piece = want.substr(colon + 1), why = "no lists";
    size_t at = std::string::npos;
    auto lists = logic::swap_in_piece(
        swofty_core::apply::content::composed_lists(list).lists, piece,
        [](const std::string &, const std::string &) { return false; }, at);
    if (at != std::string::npos && recompose(list, lists, why))
        why = "composed again";
    swofty::log("[era] %s pressed: SWOFTY_RECOMPOSE_AT_PRESS puts %s in place %lld: %s", list, piece.c_str(),
                at == std::string::npos ? -1ll : (long long)at, why.c_str());
}

void narrow(void *mode, const char *list)
{
    restore_lists();
    std::string row = virtual_lists.parse_list_bound ? virtual_row(list) : std::string();
    const char *want = row.empty() ? list : VIRTUAL_HOST;
    // A list the game loaded whose content.package names from_lists is composed in place: its own stat id, season and
    // world stay, and its own entrants come back on the next press or when the lists can't be read.
    const auto composition = virtual_lists.parse_list_bound ? swofty_core::apply::content::composed_lists(list)
                                                            : swofty_core::apply::content::Composed{};
    std::vector<std::string> composed =
        row.empty() && virtual_lists.parse_list_bound ? press_rows(list, composition, row) : std::vector<std::string>();
    const size_t seats = swofty_core::apply::content::seats_for_box(list);
    for_each_host_setup(mode, [&](uint8_t *setup) {
        int64_t count = at<int64_t>(setup, LIST_COUNT);
        if (count <= 1 || count > int64_t(LIST_SLOTS) || picker.narrowed_count == std::size(picker.narrowed))
            return;
        auto **lists = reinterpret_cast<void **>(setup + LISTS);
        void *hit = nullptr;
        for (int64_t i = 0; i < count && !hit; ++i) {
            const char *name = name_of(lists[i], LIST_NAME);
            if (name && !strcmp(name, want))
                hit = lists[i];
        }
        if (!hit)
            return;
        if (!row.empty() && filled.host != hit) {
            std::vector<std::string> rows = press_rows(list, composition, row);
            std::string why;
            std::optional<OwnSeats> own_seats;
            if (composition.drivers_by_seat && (rows.size() > 1 || rows[0] != row)) {
                own_seats = row_seats(row, why);
                if (!own_seats && virtual_lists.virtual_lines.note())
                    swofty::log("[era] %s pressed: its own row could not be read for its drivers (%s); the composed "
                                "lists keep theirs",
                                list, why.c_str());
            }
            bool ok = fill_virtual(hit, rows, why, own_seats ? &*own_seats : nullptr);
            if (!ok && (rows.size() > 1 || rows[0] != row)) {
                if (virtual_lists.virtual_lines.note())
                    swofty::log("[era] %s pressed: its from_lists could not be read (%s); its own row is read", list,
                                why.c_str());
                rows = {row};
                ok = fill_virtual(hit, rows, why);
            }
            if (virtual_lists.virtual_lines.note())
                swofty::log("[era] %s pressed: virtual list %s %s %s%s%s", list,
                            filled.row.empty() ? row.c_str() : filled.row.c_str(), ok ? "read into" : "could not be read into",
                            VIRTUAL_HOST, ok ? "" : ": ", ok ? "" : why.c_str());
            if (!ok)
                return;
            filled.label = list;
        } else if (!composed.empty() && filled.host != hit) {
            std::string why;
            std::optional<OwnSeats> own_seats;
            if (composition.drivers_by_seat)
                own_seats = seats_of(std::string("own ") + list, static_cast<const uint8_t *>(hit) + LIST_VECTOR);
            bool ok = fill_virtual(hit, composed, why, own_seats ? &*own_seats : nullptr);
            if (ok && virtual_lists.virtual_lines.note())
                swofty::log("[era] %s pressed: from_lists %s read into its own list", list, filled.row.c_str());
            else if (!ok && virtual_lists.virtual_lines.note())
                swofty::log("[era] %s pressed: its from_lists could not be read (%s); it keeps its own entrants", list,
                            why.c_str());
            if (ok) {
                filled.label = list;
                recompose_at_press(list);
            }
        }
        Narrowed &n = picker.narrowed[picker.narrowed_count++];
        n.setup = setup;
        n.count = count;
        n.kept = 1;
        n.time_trial = false;
        n.grid = {};
        std::string grid = n.grid.raise(setup, list_cars(hit).cars, seats);
        if (!grid.empty())
            swofty::log("[era] %s pressed: %s", list, grid.c_str());
        n.kept_lists[0] = hit;
        memcpy(n.lists, lists, size_t(count) * sizeof(void *));
        lists[0] = hit;
        ref<int64_t>(setup, LIST_COUNT) = 1;
        if (picker.lines.narrow.note())
            swofty::log("[era] %s offers only %s (of %lld lists)", logic::HOST, list, (long long)count);
    });
    const RuleTarget t = host_target(mode);
    forget_career_rules();
    box_rules.host = t.host;
    apply_drs(t, list);
    apply_warmers(t, list);
    apply_rev_lights(mode, list);
    apply_tyre_change(t, list);
    apply_fuel(t, list);
    apply_weekend(t, mode, list);
    // After the weekend exchange: the points swap edits the race sessions the host mode holds now.
    apply_points(t, list);
    apply_box_options(list);
    apply_grid(t, list);
    apply_quali_tyres(t, list);
}

// Composes the pressed box `list` again from `lists` in place of its record's from_lists, for a pick at its team
// select of a piece outside the field (logic::swap_in_piece): the press's parse and seating, into the list the press
// filled, so the box keeps its own stat id, season and world. The record is left as it is, so the next press reads its
// own grid again. False keeps the pressed grid; why says why.
bool recompose(const char *list, const std::vector<std::string> &lists, std::string &why)
{
    if (!list || !filled.host || filled.label != list) {
        why = "it is not the pressed box";
        return false;
    }
    if (!virtual_lists.parse_list_bound) {
        why = "the entrant list parser is not bound";
        return false;
    }
    auto composition = swofty_core::apply::content::composed_lists(list);
    composition.lists = lists;
    const std::string row = virtual_row(list);
    std::vector<std::string> rows = press_rows(list, composition, row);
    if (rows.empty() || (!row.empty() && rows.size() == 1 && rows[0] == row)) {
        why = "none of its lists is a virtual list";
        return false;
    }
    void *host = filled.host;
    std::optional<OwnSeats> own_seats;
    if (composition.drivers_by_seat) {
        if (row.empty())
            own_seats = seats_of(std::string("own ") + list, filled.own.data());
        else if (!(own_seats = row_seats(row, why)) && virtual_lists.virtual_lines.note())
            swofty::log("[era] %s picked: its own row could not be read for its drivers (%s); the composed lists keep theirs",
                        list, why.c_str());
    }
    if (!fill_virtual(host, rows, why, own_seats ? &*own_seats : nullptr)) {
        swofty::log("[era] %s picked: from_lists could not be read (%s); the pressed grid stays", list, why.c_str());
        return false;
    }
    filled.label = list;
    swofty::log("[era] %s picked: from_lists %s read into %s (%lld cars)", list, filled.row.c_str(),
                row.empty() ? list : VIRTUAL_HOST, (long long)list_cars(host).cars);
    return true;
}

// Ends the Time Trial hold, putting the Time Trial cuts back before the swap (logic::end_hold); `cuts` puts them back
// even without a swap held.
logic::CutsPutBack put_back(bool cuts)
{
    continue_grid.restore();
    return logic::end_hold(picker.narrowed, picker.narrowed_count, hold.held, hold.holding, cuts, put_back_failed);
}

}
